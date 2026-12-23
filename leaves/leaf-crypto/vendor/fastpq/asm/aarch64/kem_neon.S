#include "fastp_asm_a64.h"
/* Written by gen/main.py.
 * ML-KEM for Neon. */

FASTP_TEXT fastpq_kem_noise2_neon
/* Algorithm 8 for eta = 2 and three layers of Algorithm 9. The results are bounded by 4992 in absolute value. */
  .p2align 6
FASTP_LOCAL fastpq_kem_noise2_neon
  sub sp, sp, #32
  .cfi_def_cfa 31, 32
  stp d8, d9, [sp, #0]
  stp d10, d11, [sp, #16]
  .cfi_offset 72, -32
  .cfi_offset 73, -24
  .cfi_offset 74, -16
  .cfi_offset 75, -8
  FASTP_ADR x15, Lkem_neon_noise2
  ldr q8, [x15, #192]
  ldr q4, [x15, #64]
  ldr q19, [x15, #176]
  ldr q1, [x15, #16]
  ldr q5, [x15, #80]
  ldr q0, [x15]
  ldr q18, [x15, #160]
  mov x4, #4
  ldr q16, [x15, #128]
  ldr q2, [x15, #32]
  FASTP_ADR x3, Lkem_neon_noise2_factors
  ldr q3, [x15, #48]
  ldr q7, [x15, #112]
  ldr q6, [x15, #96]
  ldr q17, [x15, #144]
  .p2align 4
Lfastpq_kem_noise2_neon_loop:
  ldr s21, [x1, #112]
  ldr s31, [x1, #80]
  ldr s11, [x1, #48]
  ldr s20, [x1]
  ldr s10, [x1, #16]
  tbl v24.16b, {v21.16b}, v0.16b
  tbl v31.16b, {v31.16b}, v0.16b
  ldr s30, [x1, #32]
  tbl v11.16b, {v11.16b}, v0.16b
  ushl v11.16b, v11.16b, v1.16b
  tbl v28.16b, {v10.16b}, v0.16b
  ldr s27, [x1, #64]
  tbl v30.16b, {v30.16b}, v0.16b
  tbl v26.16b, {v20.16b}, v0.16b
  ushl v30.16b, v30.16b, v1.16b
  ushl v29.16b, v24.16b, v1.16b
  ushl v25.16b, v31.16b, v1.16b
  bif v25.16b, v3.16b, v2.16b
  tbl v22.16b, {v27.16b}, v0.16b
  bif v29.16b, v3.16b, v2.16b
  ldr s9, [x1, #96]
  tbl v23.16b, {v9.16b}, v0.16b
  tbl v10.16b, {v6.16b, v7.16b}, v25.16b
  ushl v9.16b, v28.16b, v1.16b
  bif v9.16b, v3.16b, v2.16b
  tbl v28.16b, {v4.16b, v5.16b}, v9.16b
  ushl v25.16b, v22.16b, v1.16b
  bif v11.16b, v3.16b, v2.16b
  bif v30.16b, v3.16b, v2.16b
  ushl v20.16b, v23.16b, v1.16b
  ushl v24.16b, v26.16b, v1.16b
  tbl v26.16b, {v18.16b, v19.16b}, v29.16b
  tbl v31.16b, {v16.16b, v17.16b}, v11.16b
  add v27.8h, v28.8h, v10.8h
  add v21.8h, v31.8h, v26.8h
  tbl v26.16b, {v16.16b, v17.16b}, v29.16b
  bif v25.16b, v3.16b, v2.16b
  bif v20.16b, v3.16b, v2.16b
  tbl v23.16b, {v18.16b, v19.16b}, v11.16b
  add v29.8h, v23.8h, v26.8h
  bif v24.16b, v3.16b, v2.16b
  sub v26.8h, v27.8h, v21.8h
  tbl v24.16b, {v4.16b, v5.16b}, v24.16b
  add v21.8h, v27.8h, v21.8h
  ldr q9, [x3]
  sqrdmulh v27.8h, v26.8h, v9.h[3]
  tbl v23.16b, {v6.16b, v7.16b}, v25.16b
  mul v26.8h, v26.8h, v9.h[2]
  sub v10.8h, v28.8h, v10.8h
  tbl v22.16b, {v16.16b, v17.16b}, v20.16b
  sub v25.8h, v10.8h, v29.8h
  tbl v11.16b, {v18.16b, v19.16b}, v30.16b
  tbl v28.16b, {v18.16b, v19.16b}, v20.16b
  tbl v30.16b, {v16.16b, v17.16b}, v30.16b
  sqrdmulh v31.8h, v21.8h, v9.h[1]
  add v29.8h, v10.8h, v29.8h
  add v10.8h, v24.8h, v23.8h
  mls v26.8h, v27.8h, v8.h[0]
  add v11.8h, v11.8h, v22.8h
  add v22.8h, v30.8h, v28.8h
  sqrdmulh v27.8h, v25.8h, v9.h[7]
  sub v30.8h, v24.8h, v23.8h
  mul v28.8h, v29.8h, v9.h[4]
  sub v23.8h, v10.8h, v22.8h
  mul v20.8h, v21.8h, v9.h[0]
  mls v20.8h, v31.8h, v8.h[0]
  sub v31.8h, v23.8h, v26.8h
  sqrdmulh v21.8h, v29.8h, v9.h[5]
  add v29.8h, v30.8h, v11.8h
  add v22.8h, v10.8h, v22.8h
  mul v24.8h, v25.8h, v9.h[6]
  mls v24.8h, v27.8h, v8.h[0]
  sub v25.8h, v30.8h, v11.8h
  sub v27.8h, v25.8h, v24.8h
  sub v10.8h, v22.8h, v20.8h
  str q31, [x0, #192]
  add v30.8h, v25.8h, v24.8h
  add x1, x1, #4
  mls v28.8h, v21.8h, v8.h[0]
  str q30, [x0, #384]
  add v25.8h, v29.8h, v28.8h
  add v24.8h, v23.8h, v26.8h
  str q24, [x0, #128]
  str q25, [x0, #256]
  sub v31.8h, v29.8h, v28.8h
  str q27, [x0, #448]
  add v11.8h, v22.8h, v20.8h
  str q10, [x0, #64]
  str q31, [x0, #320]
  str q11, [x0]
  add x0, x0, #16
  subs x4, x4, #1
  b.ne Lfastpq_kem_noise2_neon_loop
  ldp d8, d9, [sp, #0]
  ldp d10, d11, [sp, #16]
  add sp, sp, #32
  .cfi_def_cfa 31, 0
  .cfi_restore 72
  .cfi_restore 73
  .cfi_restore 74
  .cfi_restore 75
  ret
FASTP_END fastpq_kem_noise2_neon

FASTP_TEXT fastpq_kem_noise3_neon
/* Algorithm 8 for eta = 3 and three layers of Algorithm 9, with 256 bytes of scratch at x2. The results are bounded by 5035 in absolute value. */
  .p2align 6
FASTP_LOCAL fastpq_kem_noise3_neon
  mov x3, #4
  mov x4, x2
Lfastpq_kem_noise3_neon_count:
  movi v23.16b, #252
  movi v26.16b, #192
  movi v29.16b, #142
  movi v28.16b, #3
  movi v16.16b, #15
  movi v25.16b, #56
  ld3 {v2.16b, v3.16b, v4.16b}, [x1], #48
  eor v3.16b, v3.16b, v29.16b
  movi v27.16b, #240
  movi v6.16b, #227
  eor v21.16b, v4.16b, v6.16b
  movi v18.16b, #63
  eor v24.16b, v2.16b, v25.16b
  and v29.16b, v24.16b, v18.16b
  and v6.16b, v3.16b, v16.16b
  and v3.16b, v3.16b, v27.16b
  and v20.16b, v21.16b, v28.16b
  orr v28.16b, v3.16b, v20.16b
  cnt v7.16b, v28.16b
  cnt v30.16b, v29.16b
  and v31.16b, v24.16b, v26.16b
  orr v27.16b, v31.16b, v6.16b
  and v31.16b, v21.16b, v23.16b
  cnt v26.16b, v31.16b
  zip2 v16.16b, v7.16b, v26.16b
  zip1 v31.16b, v7.16b, v26.16b
  cnt v2.16b, v27.16b
  zip2 v26.16b, v30.16b, v2.16b
  zip1 v2.16b, v30.16b, v2.16b
  zip2 v28.8h, v26.8h, v16.8h
  zip2 v7.8h, v2.8h, v31.8h
  zip1 v17.8h, v2.8h, v31.8h
  zip1 v29.8h, v26.8h, v16.8h
  stp q29, q28, [x4, #32]
  stp q17, q7, [x4]
  add x4, x4, #64
  subs x3, x3, #1
  b.ne Lfastpq_kem_noise3_neon_count
  FASTP_ADR x1, Lkem_neon_noise3
  ldr q18, [x1, #16]
  ldr q21, [x1, #32]
  ldr q2, [x1, #80]
  ldr q23, [x1, #64]
  FASTP_ADR x6, Lkem_neon_noise3_factors
  mov x7, #4
  ldr q22, [x1, #48]
  ldr q19, [x1]
  .p2align 4
Lfastpq_kem_noise3_neon_loop:
  ldr d5, [x2, #224]
  ldr d6, [x2, #96]
  ldr d29, [x2, #160]
  ldr d7, [x2, #32]
  add v26.8b, v7.8b, v19.8b
  ldr d1, [x2, #128]
  add v17.8b, v5.8b, v19.8b
  zip1 v30.16b, v7.16b, v26.16b
  tbl v7.16b, {v18.16b}, v30.16b
  add v30.8b, v29.8b, v19.8b
  ldr d16, [x2, #192]
  ldr d27, [x2, #64]
  add v0.8b, v6.8b, v19.8b
  ldr d4, [x2]
  zip1 v30.16b, v29.16b, v30.16b
  tbl v3.16b, {v21.16b}, v30.16b
  zip1 v6.16b, v6.16b, v0.16b
  tbl v0.16b, {v23.16b}, v6.16b
  zip1 v30.16b, v5.16b, v17.16b
  add v28.8b, v27.8b, v19.8b
  tbl v24.16b, {v22.16b}, v30.16b
  add v29.8b, v4.8b, v19.8b
  add v26.8b, v1.8b, v19.8b
  zip1 v31.16b, v4.16b, v29.16b
  zip1 v29.16b, v1.16b, v26.16b
  add v24.8h, v0.8h, v24.8h
  tbl v20.16b, {v23.16b}, v30.16b
  tbl v4.16b, {v21.16b}, v29.16b
  sub v1.8h, v7.8h, v3.8h
  sub v17.8h, v1.8h, v24.8h
  tbl v26.16b, {v22.16b}, v6.16b
  add v6.8b, v16.8b, v19.8b
  ldr q0, [x6]
  zip1 v25.16b, v27.16b, v28.16b
  tbl v28.16b, {v22.16b}, v25.16b
  zip1 v16.16b, v16.16b, v6.16b
  sqrdmulh v29.8h, v17.8h, v0.h[7]
  add v3.8h, v7.8h, v3.8h
  tbl v30.16b, {v18.16b}, v31.16b
  add v7.8h, v1.8h, v24.8h
  add v31.8h, v26.8h, v20.8h
  sub v5.8h, v3.8h, v31.8h
  add v3.8h, v3.8h, v31.8h
  mul v24.8h, v17.8h, v0.h[6]
  tbl v17.16b, {v23.16b}, v16.16b
  mul v20.8h, v5.8h, v0.h[2]
  sqrdmulh v31.8h, v5.8h, v0.h[3]
  mls v20.8h, v31.8h, v2.h[0]
  tbl v26.16b, {v22.16b}, v16.16b
  tbl v27.16b, {v23.16b}, v25.16b
  mls v24.8h, v29.8h, v2.h[0]
  add x2, x2, #8
  add v25.8h, v27.8h, v26.8h
  add v28.8h, v28.8h, v17.8h
  add v16.8h, v30.8h, v4.8h
  sub v27.8h, v30.8h, v4.8h
  sqrdmulh v17.8h, v7.8h, v0.h[5]
  add v6.8h, v27.8h, v25.8h
  sqrdmulh v30.8h, v3.8h, v0.h[1]
  sub v4.8h, v16.8h, v28.8h
  add v1.8h, v4.8h, v20.8h
  str q1, [x0, #128]
  mul v29.8h, v3.8h, v0.h[0]
  mul v7.8h, v7.8h, v0.h[4]
  sub v1.8h, v4.8h, v20.8h
  sub v0.8h, v27.8h, v25.8h
  sub v20.8h, v0.8h, v24.8h
  str q1, [x0, #192]
  mls v29.8h, v30.8h, v2.h[0]
  str q20, [x0, #448]
  add v30.8h, v16.8h, v28.8h
  mls v7.8h, v17.8h, v2.h[0]
  add v3.8h, v30.8h, v29.8h
  str q3, [x0]
  add v25.8h, v6.8h, v7.8h
  str q25, [x0, #256]
  add v5.8h, v0.8h, v24.8h
  sub v27.8h, v30.8h, v29.8h
  str q27, [x0, #64]
  str q5, [x0, #384]
  sub v4.8h, v6.8h, v7.8h
  str q4, [x0, #320]
  add x0, x0, #16
  subs x7, x7, #1
  b.ne Lfastpq_kem_noise3_neon_loop
  ret
FASTP_END fastpq_kem_noise3_neon

FASTP_TEXT fastpq_kem_expand10_neon
/* Decompress10 of ByteDecode10 and three layers of Algorithm 9. The results are bounded by 8817 in absolute value. */
  .p2align 6
FASTP_LOCAL fastpq_kem_expand10_neon
  FASTP_ADR x3, Lkem_neon_expand10_factors
  FASTP_ADR x16, Lkem_neon_expand10
  ldr q0, [x16]
  add x1, x1, #128
  mov x4, #4
  ldr q4, [x16, #64]
  ldr q3, [x16, #48]
  ldr q2, [x16, #32]
  ldr q1, [x16, #16]
  .p2align 4
Lfastpq_kem_expand10_neon_loop:
  ldur q22, [x1, #146]
  ldur q30, [x1, #106]
  tbl v19.16b, {v22.16b}, v4.16b
  ushl v25.8h, v19.8h, v1.8h
  ldur q29, [x1, #-8]
  and v26.16b, v25.16b, v2.16b
  ldur q21, [x1, #-48]
  ldur q17, [x1, #66]
  sqrdmulh v6.8h, v26.8h, v3.h[0]
  ldur q24, [x1, #26]
  tbl v20.16b, {v17.16b}, v4.16b
  tbl v7.16b, {v30.16b}, v4.16b
  ushl v16.8h, v7.8h, v1.8h
  and v31.16b, v16.16b, v2.16b
  ldur q16, [x1, #-88]
  ldr q5, [x3]
  tbl v7.16b, {v29.16b}, v0.16b
  tbl v30.16b, {v24.16b}, v4.16b
  ushl v17.8h, v7.8h, v1.8h
  sqrdmulh v26.8h, v6.8h, v5.h[1]
  ushl v18.8h, v20.8h, v1.8h
  mul v19.8h, v6.8h, v5.h[0]
  sqrdmulh v24.8h, v31.8h, v3.h[0]
  sqrdmulh v7.8h, v24.8h, v5.h[1]
  and v28.16b, v18.16b, v2.16b
  ushl v23.8h, v30.8h, v1.8h
  and v18.16b, v17.16b, v2.16b
  sqrdmulh v29.8h, v28.8h, v3.h[0]
  sqrdmulh v27.8h, v18.8h, v3.h[0]
  tbl v22.16b, {v21.16b}, v0.16b
  mls v19.8h, v26.8h, v3.h[0]
  sub v20.8h, v27.8h, v19.8h
  sqrdmulh v18.8h, v20.8h, v5.h[5]
  and v21.16b, v23.16b, v2.16b
  sqrdmulh v17.8h, v21.8h, v3.h[0]
  tbl v16.16b, {v16.16b}, v0.16b
  ushl v25.8h, v22.8h, v1.8h
  mul v24.8h, v24.8h, v5.h[0]
  sqrdmulh v22.8h, v17.8h, v5.h[1]
  and v25.16b, v25.16b, v2.16b
  sqrdmulh v21.8h, v25.8h, v3.h[0]
  ldur q30, [x1, #-128]
  tbl v30.16b, {v30.16b}, v0.16b
  mul v23.8h, v17.8h, v5.h[0]
  mls v23.8h, v22.8h, v3.h[0]
  ushl v16.8h, v16.8h, v1.8h
  and v25.16b, v16.16b, v2.16b
  mls v24.8h, v7.8h, v3.h[0]
  sub v28.8h, v21.8h, v24.8h
  sqrdmulh v22.8h, v29.8h, v5.h[1]
  add v19.8h, v27.8h, v19.8h
  mul v7.8h, v29.8h, v5.h[0]
  sqrdmulh v27.8h, v25.8h, v3.h[0]
  mls v7.8h, v22.8h, v3.h[0]
  sqrdmulh v6.8h, v19.8h, v5.h[3]
  ushl v30.8h, v30.8h, v1.8h
  add v16.8h, v27.8h, v7.8h
  and v26.16b, v30.16b, v2.16b
  add v25.8h, v21.8h, v24.8h
  sqrdmulh v29.8h, v26.8h, v3.h[0]
  mul v31.8h, v19.8h, v5.h[2]
  mul v26.8h, v20.8h, v5.h[4]
  sub v17.8h, v27.8h, v7.8h
  mls v26.8h, v18.8h, v3.h[0]
  add v30.8h, v17.8h, v26.8h
  sqrdmulh v20.8h, v28.8h, v5.h[5]
  sub v26.8h, v17.8h, v26.8h
  mls v31.8h, v6.8h, v3.h[0]
  sub v18.8h, v16.8h, v31.8h
  mul v27.8h, v28.8h, v5.h[4]
  mls v27.8h, v20.8h, v3.h[0]
  add v22.8h, v29.8h, v23.8h
  sub v19.8h, v29.8h, v23.8h
  mul v21.8h, v25.8h, v5.h[2]
  sqrdmulh v7.8h, v25.8h, v5.h[3]
  add v17.8h, v16.8h, v31.8h
  sqrdmulh v16.8h, v17.8h, v5.h[7]
  sub v29.8h, v19.8h, v27.8h
  add x1, x1, #10
  mls v21.8h, v7.8h, v3.h[0]
  add v31.8h, v22.8h, v21.8h
  ldr q6, [x3, #16]
  mul v5.8h, v17.8h, v5.h[6]
  mls v5.8h, v16.8h, v3.h[0]
  sqrdmulh v7.8h, v30.8h, v6.h[3]
  mul v20.8h, v30.8h, v6.h[2]
  sqrdmulh v25.8h, v26.8h, v6.h[5]
  add v30.8h, v31.8h, v5.8h
  add v23.8h, v19.8h, v27.8h
  mls v20.8h, v7.8h, v3.h[0]
  mul v28.8h, v18.8h, v6.h[0]
  sub v19.8h, v23.8h, v20.8h
  add v20.8h, v23.8h, v20.8h
  sqrdmulh v7.8h, v18.8h, v6.h[1]
  sub v17.8h, v22.8h, v21.8h
  sub v24.8h, v31.8h, v5.8h
  mul v26.8h, v26.8h, v6.h[4]
  mls v26.8h, v25.8h, v3.h[0]
  sub v22.8h, v29.8h, v26.8h
  add v25.8h, v29.8h, v26.8h
  mls v28.8h, v7.8h, v3.h[0]
  str q25, [x0, #384]
  sub v16.8h, v17.8h, v28.8h
  str q16, [x0, #192]
  str q22, [x0, #448]
  str q19, [x0, #320]
  add v28.8h, v17.8h, v28.8h
  str q20, [x0, #256]
  str q24, [x0, #64]
  str q30, [x0]
  str q28, [x0, #128]
  add x0, x0, #16
  subs x4, x4, #1
  b.ne Lfastpq_kem_expand10_neon_loop
  ret
FASTP_END fastpq_kem_expand10_neon

FASTP_TEXT fastpq_kem_expand11_neon
/* Decompress11 of ByteDecode11 and three layers of Algorithm 9. The results are bounded by 8817 in absolute value. */
  .p2align 6
FASTP_LOCAL fastpq_kem_expand11_neon
  sub sp, sp, #16
  .cfi_def_cfa 31, 16
  stp d8, d9, [sp, #0]
  .cfi_offset 72, -16
  .cfi_offset 73, -8
  add x1, x1, #128
  FASTP_ADR x17, Lkem_neon_expand11
  ldr q7, [x17, #112]
  ldr q4, [x17, #64]
  ldr q1, [x17, #16]
  mov x4, #4
  ldr q6, [x17, #96]
  FASTP_ADR x3, Lkem_neon_expand11_factors
  ldr q5, [x17, #80]
  ldr q0, [x17]
  ldr q2, [x17, #32]
  ldr q3, [x17, #48]
  .p2align 4
Lfastpq_kem_expand11_neon_loop:
  ldur q16, [x1, #175]
  ldur q9, [x1, #131]
  ldur q23, [x1, #87]
  ldur q22, [x1, #43]
  tbl v24.16b, {v16.16b}, v6.16b
  ldur q20, [x1, #4]
  tbl v27.16b, {v16.16b}, v7.16b
  tbl v19.16b, {v9.16b}, v6.16b
  ldur q26, [x1, #-40]
  tbl v28.16b, {v9.16b}, v7.16b
  ushl v17.8h, v24.8h, v1.8h
  ushl v24.8h, v27.8h, v3.8h
  tbl v21.16b, {v20.16b}, v2.16b
  ldr q8, [x3]
  ushl v27.8h, v28.8h, v3.8h
  ldur q31, [x1, #-84]
  orr v9.16b, v17.16b, v24.16b
  ushl v19.8h, v19.8h, v1.8h
  and v18.16b, v9.16b, v4.16b
  tbl v17.16b, {v20.16b}, v0.16b
  tbl v20.16b, {v26.16b}, v2.16b
  tbl v16.16b, {v23.16b}, v7.16b
  orr v28.16b, v19.16b, v27.16b
  tbl v30.16b, {v23.16b}, v6.16b
  and v29.16b, v28.16b, v4.16b
  ushl v19.8h, v17.8h, v1.8h
  ushl v17.8h, v21.8h, v3.8h
  ushl v28.8h, v30.8h, v1.8h
  orr v25.16b, v19.16b, v17.16b
  sqrdmulh v9.8h, v18.8h, v5.h[0]
  tbl v27.16b, {v22.16b}, v6.16b
  ushl v21.8h, v16.8h, v3.8h
  tbl v23.16b, {v22.16b}, v7.16b
  ushl v17.8h, v20.8h, v3.8h
  sqrdmulh v16.8h, v29.8h, v5.h[0]
  sqrdmulh v29.8h, v9.8h, v8.h[1]
  ushl v18.8h, v23.8h, v3.8h
  mul v19.8h, v9.8h, v8.h[0]
  tbl v23.16b, {v26.16b}, v0.16b
  and v25.16b, v25.16b, v4.16b
  sqrdmulh v20.8h, v25.8h, v5.h[0]
  tbl v22.16b, {v31.16b}, v2.16b
  orr v21.16b, v28.16b, v21.16b
  ushl v26.8h, v27.8h, v1.8h
  mls v19.8h, v29.8h, v5.h[0]
  ldur q24, [x1, #-128]
  tbl v27.16b, {v31.16b}, v0.16b
  orr v26.16b, v26.16b, v18.16b
  and v21.16b, v21.16b, v4.16b
  sqrdmulh v31.8h, v16.8h, v8.h[1]
  sub v18.8h, v20.8h, v19.8h
  sqrdmulh v30.8h, v18.8h, v8.h[5]
  tbl v25.16b, {v24.16b}, v2.16b
  ushl v28.8h, v23.8h, v1.8h
  sqrdmulh v9.8h, v21.8h, v5.h[0]
  sqrdmulh v21.8h, v9.8h, v8.h[1]
  add v29.8h, v20.8h, v19.8h
  orr v23.16b, v28.16b, v17.16b
  mul v17.8h, v9.8h, v8.h[0]
  mls v17.8h, v21.8h, v5.h[0]
  and v9.16b, v26.16b, v4.16b
  and v21.16b, v23.16b, v4.16b
  sqrdmulh v19.8h, v9.8h, v5.h[0]
  sqrdmulh v28.8h, v21.8h, v5.h[0]
  ushl v21.8h, v27.8h, v1.8h
  tbl v23.16b, {v24.16b}, v0.16b
  ushl v9.8h, v22.8h, v3.8h
  mul v27.8h, v16.8h, v8.h[0]
  sqrdmulh v24.8h, v29.8h, v8.h[3]
  orr v9.16b, v21.16b, v9.16b
  and v21.16b, v9.16b, v4.16b
  mls v27.8h, v31.8h, v5.h[0]
  add v22.8h, v28.8h, v27.8h
  sqrdmulh v9.8h, v22.8h, v8.h[3]
  mul v31.8h, v18.8h, v8.h[4]
  sqrdmulh v20.8h, v19.8h, v8.h[1]
  ushl v16.8h, v25.8h, v3.8h
  sqrdmulh v26.8h, v21.8h, v5.h[0]
  add v25.8h, v26.8h, v17.8h
  mul v18.8h, v19.8h, v8.h[0]
  mul v19.8h, v29.8h, v8.h[2]
  sub v21.8h, v26.8h, v17.8h
  ushl v23.8h, v23.8h, v1.8h
  mls v18.8h, v20.8h, v5.h[0]
  mls v31.8h, v30.8h, v5.h[0]
  sub v27.8h, v28.8h, v27.8h
  orr v29.16b, v23.16b, v16.16b
  mls v19.8h, v24.8h, v5.h[0]
  add v17.8h, v25.8h, v19.8h
  sqrdmulh v28.8h, v17.8h, v8.h[7]
  add v23.8h, v21.8h, v31.8h
  sub v24.8h, v25.8h, v19.8h
  mul v30.8h, v22.8h, v8.h[2]
  and v20.16b, v29.16b, v4.16b
  mul v16.8h, v17.8h, v8.h[6]
  sqrdmulh v25.8h, v20.8h, v5.h[0]
  add v29.8h, v25.8h, v18.8h
  sub v19.8h, v21.8h, v31.8h
  mls v16.8h, v28.8h, v5.h[0]
  mls v30.8h, v9.8h, v5.h[0]
  add v17.8h, v29.8h, v30.8h
  ldr q9, [x3, #16]
  mul v31.8h, v23.8h, v9.h[2]
  sub v22.8h, v25.8h, v18.8h
  add x1, x1, #11
  sqrdmulh v20.8h, v27.8h, v8.h[5]
  sub v28.8h, v17.8h, v16.8h
  sqrdmulh v23.8h, v23.8h, v9.h[3]
  add v17.8h, v17.8h, v16.8h
  mul v18.8h, v27.8h, v8.h[4]
  mul v16.8h, v24.8h, v9.h[0]
  mls v18.8h, v20.8h, v5.h[0]
  add v20.8h, v22.8h, v18.8h
  mls v31.8h, v23.8h, v5.h[0]
  sub v29.8h, v29.8h, v30.8h
  sub v8.8h, v20.8h, v31.8h
  sqrdmulh v30.8h, v19.8h, v9.h[5]
  sub v18.8h, v22.8h, v18.8h
  sqrdmulh v21.8h, v24.8h, v9.h[1]
  str q28, [x0, #64]
  mls v16.8h, v21.8h, v5.h[0]
  sub v23.8h, v29.8h, v16.8h
  str q17, [x0]
  add v22.8h, v29.8h, v16.8h
  str q23, [x0, #192]
  str q8, [x0, #320]
  str q22, [x0, #128]
  mul v24.8h, v19.8h, v9.h[4]
  add v26.8h, v20.8h, v31.8h
  mls v24.8h, v30.8h, v5.h[0]
  sub v21.8h, v18.8h, v24.8h
  str q21, [x0, #448]
  add v21.8h, v18.8h, v24.8h
  str q21, [x0, #384]
  str q26, [x0, #256]
  add x0, x0, #16
  subs x4, x4, #1
  b.ne Lfastpq_kem_expand11_neon_loop
  ldp d8, d9, [sp, #0]
  add sp, sp, #16
  .cfi_def_cfa 31, 0
  .cfi_restore 72
  .cfi_restore 73
  ret
FASTP_END fastpq_kem_expand11_neon

FASTP_TEXT fastpq_kem_to_order_neon
/* The layers of Algorithm 9 on i3 to i0, in place, in FIPS order. From halfwords with |x| <= 8817 to halfwords with |x| <= 17588. */
  .p2align 6
FASTP_LOCAL fastpq_kem_to_order_neon
  sub sp, sp, #64
  .cfi_def_cfa 31, 64
  stp d8, d9, [sp, #0]
  stp d10, d11, [sp, #16]
  stp d12, d13, [sp, #32]
  stp d14, d15, [sp, #48]
  .cfi_offset 72, -64
  .cfi_offset 73, -56
  .cfi_offset 74, -48
  .cfi_offset 75, -40
  .cfi_offset 76, -32
  .cfi_offset 77, -24
  .cfi_offset 78, -16
  .cfi_offset 79, -8
  FASTP_ADR x1, Lkem_neon_to_order_factors
  ldp q19, q3, [x0, #32]
  ldr q7, [x1]
  mul v2.8h, v19.8h, v7.h[0]
  FASTP_ADR x3, Lkem_neon_to_order
  ldr q5, [x3]
  ldp q24, q27, [x0, #96]
  mul v16.8h, v27.8h, v7.h[2]
  sqrdmulh v6.8h, v3.8h, v7.h[1]
  ldr q31, [x1, #32]
  ldp q18, q17, [x0, #64]
  mul v20.8h, v3.8h, v7.h[0]
  mls v20.8h, v6.8h, v5.h[0]
  sqrdmulh v3.8h, v24.8h, v7.h[3]
  ldr q10, [x1, #16]
  sqrdmulh v29.8h, v27.8h, v7.h[3]
  mls v16.8h, v29.8h, v5.h[0]
  sub v21.8h, v17.8h, v16.8h
  sqrdmulh v22.8h, v21.8h, v10.h[3]
  sqrdmulh v26.8h, v19.8h, v7.h[1]
  ldr q29, [x1, #112]
  mls v2.8h, v26.8h, v5.h[0]
  mul v25.8h, v24.8h, v7.h[2]
  ldr q1, [x1, #144]
  mls v25.8h, v3.8h, v5.h[0]
  ldp q28, q30, [x0]
  add v14.8h, v30.8h, v20.8h
  mul v19.8h, v21.8h, v10.h[2]
  sqrdmulh v0.8h, v14.8h, v7.h[5]
  sub v6.8h, v28.8h, v2.8h
  sub v15.8h, v18.8h, v25.8h
  sub v24.8h, v30.8h, v20.8h
  ldr q20, [x1, #96]
  sqrdmulh v12.8h, v24.8h, v7.h[7]
  mul v27.8h, v14.8h, v7.h[4]
  mls v27.8h, v0.8h, v5.h[0]
  mul v3.8h, v24.8h, v7.h[6]
  add v8.8h, v28.8h, v2.8h
  sub v23.8h, v8.8h, v27.8h
  mls v19.8h, v22.8h, v5.h[0]
  mls v3.8h, v12.8h, v5.h[0]
  sub v14.8h, v6.8h, v3.8h
  add v30.8h, v8.8h, v27.8h
  add v2.8h, v15.8h, v19.8h
  mov x3, #3
  ldr q11, [x1, #48]
  add v12.8h, v6.8h, v3.8h
  add v16.8h, v17.8h, v16.8h
  trn2 v28.2d, v30.2d, v23.2d
  sqrdmulh v3.8h, v16.8h, v10.h[1]
  sub v4.8h, v15.8h, v19.8h
  trn2 v0.2d, v12.2d, v14.2d
  mul v21.8h, v16.8h, v10.h[0]
  mls v21.8h, v3.8h, v5.h[0]
  add v24.8h, v18.8h, v25.8h
  add v13.8h, v24.8h, v21.8h
  trn1 v7.2d, v12.2d, v14.2d
  sub v26.8h, v24.8h, v21.8h
  ldr q17, [x1, #128]
  trn2 v6.2d, v13.2d, v26.2d
  sqrdmulh v24.8h, v6.8h, v29.8h
  trn1 v21.2d, v13.2d, v26.2d
  ldr q27, [x1, #80]
  trn1 v3.2d, v30.2d, v23.2d
  sqrdmulh v18.8h, v28.8h, v11.8h
  sqrdmulh v22.8h, v0.8h, v27.8h
  trn1 v19.2d, v2.2d, v4.2d
  ldr q16, [x1, #64]
  trn2 v23.2d, v2.2d, v4.2d
  .p2align 4
Lfastpq_kem_to_order_neon_loop:
  ldp q29, q27, [x0, #224]
  mul v4.8h, v28.8h, v31.8h
  ldp q14, q2, [x0, #160]
  ldr q12, [x1, #288]
  mul v10.8h, v23.8h, v17.8h
  ldr q17, [x1, #208]
  mul v9.8h, v29.8h, v12.h[2]
  mul v15.8h, v14.8h, v12.h[0]
  sqrdmulh v11.8h, v23.8h, v1.8h
  mls v4.8h, v18.8h, v5.h[0]
  sqrdmulh v28.8h, v27.8h, v12.h[3]
  mul v20.8h, v6.8h, v20.8h
  ldp q23, q6, [x0, #128]
  mls v20.8h, v24.8h, v5.h[0]
  sub v31.8h, v21.8h, v20.8h
  ldr q24, [x1, #176]
  mul v13.8h, v2.8h, v12.h[0]
  sqrdmulh v18.8h, v2.8h, v12.h[1]
  mls v13.8h, v18.8h, v5.h[0]
  mls v10.8h, v11.8h, v5.h[0]
  sqrdmulh v29.8h, v29.8h, v12.h[3]
  ldr q25, [x1, #224]
  mls v9.8h, v29.8h, v5.h[0]
  mul v29.8h, v27.8h, v12.h[2]
  add v8.8h, v6.8h, v13.8h
  sqrdmulh v27.8h, v14.8h, v12.h[1]
  add v30.8h, v3.8h, v4.8h
  mls v15.8h, v27.8h, v5.h[0]
  add v1.8h, v23.8h, v15.8h
  ldr q2, [x1, #304]
  sub v26.8h, v3.8h, v4.8h
  trn2 v3.4s, v30.4s, v26.4s
  mls v29.8h, v28.8h, v5.h[0]
  mul v0.8h, v0.8h, v16.8h
  mls v0.8h, v22.8h, v5.h[0]
  ldr q16, [x1, #192]
  add v28.8h, v21.8h, v20.8h
  ldr q20, [x1, #272]
  sub v14.8h, v19.8h, v10.8h
  sub v11.8h, v23.8h, v15.8h
  add v21.8h, v19.8h, v10.8h
  ldr q19, [x1, #160]
  trn2 v10.4s, v21.4s, v14.4s
  mul v15.8h, v8.8h, v12.h[4]
  sub v6.8h, v6.8h, v13.8h
  mul v18.8h, v6.8h, v12.h[6]
  trn2 v27.4s, v28.4s, v31.4s
  sqrdmulh v13.8h, v8.8h, v12.h[5]
  trn1 v26.4s, v30.4s, v26.4s
  ldr q4, [x1, #240]
  trn1 v23.4s, v28.4s, v31.4s
  sub v31.8h, v7.8h, v0.8h
  add v22.8h, v7.8h, v0.8h
  sqrdmulh v0.8h, v6.8h, v12.h[7]
  trn2 v30.4s, v22.4s, v31.4s
  ldr q6, [x1, #256]
  mls v15.8h, v13.8h, v5.h[0]
  add v28.8h, v1.8h, v15.8h
  mul v12.8h, v27.8h, v25.8h
  sub v13.8h, v1.8h, v15.8h
  mul v19.8h, v3.8h, v19.8h
  sqrdmulh v1.8h, v27.8h, v4.8h
  mul v27.8h, v30.8h, v16.8h
  ldr q4, [x1, #336]
  sqrdmulh v16.8h, v30.8h, v17.8h
  mls v12.8h, v1.8h, v5.h[0]
  ldp q8, q25, [x0, #192]
  sqrdmulh v17.8h, v3.8h, v24.8h
  mls v27.8h, v16.8h, v5.h[0]
  mul v24.8h, v10.8h, v6.8h
  mls v18.8h, v0.8h, v5.h[0]
  add v7.8h, v11.8h, v18.8h
  add v1.8h, v25.8h, v29.8h
  sqrdmulh v3.8h, v1.8h, v2.h[1]
  sub v15.8h, v25.8h, v29.8h
  sub v29.8h, v11.8h, v18.8h
  sqrdmulh v18.8h, v10.8h, v20.8h
  trn2 v0.2d, v7.2d, v29.2d
  ldr q20, [x1, #384]
  add v10.8h, v23.8h, v12.8h
  ldr q6, [x1, #368]
  trn1 v11.4s, v22.4s, v31.4s
  ldr q31, [x1, #320]
  trn1 v16.4s, v21.4s, v14.4s
  add v14.8h, v11.8h, v27.8h
  mls v19.8h, v17.8h, v5.h[0]
  sqrdmulh v22.8h, v0.8h, v6.8h
  sub v25.8h, v23.8h, v12.8h
  zip2 v30.4s, v10.4s, v25.4s
  sub v23.8h, v11.8h, v27.8h
  zip1 v12.4s, v14.4s, v23.4s
  zip1 v11.4s, v10.4s, v25.4s
  ldr q17, [x1, #416]
  mul v6.8h, v1.8h, v2.h[0]
  mls v6.8h, v3.8h, v5.h[0]
  mls v24.8h, v18.8h, v5.h[0]
  mul v27.8h, v15.8h, v2.h[2]
  stp q11, q30, [x0, #64]
  sqrdmulh v18.8h, v15.8h, v2.h[3]
  ldr q1, [x1, #432]
  sub v30.8h, v8.8h, v9.8h
  add v15.8h, v8.8h, v9.8h
  add v10.8h, v26.8h, v19.8h
  mls v27.8h, v18.8h, v5.h[0]
  sub v25.8h, v26.8h, v19.8h
  zip2 v18.4s, v10.4s, v25.4s
  sub v2.8h, v16.8h, v24.8h
  sub v9.8h, v30.8h, v27.8h
  trn1 v7.2d, v7.2d, v29.2d
  add v21.8h, v15.8h, v6.8h
  ldr q19, [x1, #400]
  add v11.8h, v16.8h, v24.8h
  trn1 v3.2d, v28.2d, v13.2d
  zip2 v29.4s, v11.4s, v2.4s
  ldr q16, [x1, #352]
  add x1, x1, #288
  sub v15.8h, v15.8h, v6.8h
  trn2 v6.2d, v21.2d, v15.2d
  sqrdmulh v24.8h, v6.8h, v19.8h
  trn1 v21.2d, v21.2d, v15.2d
  zip2 v26.4s, v14.4s, v23.4s
  zip1 v19.4s, v10.4s, v25.4s
  stp q19, q18, [x0]
  trn2 v28.2d, v28.2d, v13.2d
  add v13.8h, v30.8h, v27.8h
  sqrdmulh v18.8h, v28.8h, v4.8h
  trn1 v19.2d, v13.2d, v9.2d
  zip1 v30.4s, v11.4s, v2.4s
  stp q30, q29, [x0, #96]
  stp q12, q26, [x0, #32]
  add x0, x0, #128
  trn2 v23.2d, v13.2d, v9.2d
  subs x3, x3, #1
  b.ne Lfastpq_kem_to_order_neon_loop
  mul v11.8h, v28.8h, v31.8h
  sqrdmulh v4.8h, v23.8h, v1.8h
  ldr q13, [x1, #224]
  mul v29.8h, v6.8h, v20.8h
  mls v11.8h, v18.8h, v5.h[0]
  add v30.8h, v3.8h, v11.8h
  mul v8.8h, v23.8h, v17.8h
  mls v8.8h, v4.8h, v5.h[0]
  sub v31.8h, v19.8h, v8.8h
  mls v29.8h, v24.8h, v5.h[0]
  sub v12.8h, v21.8h, v29.8h
  add v19.8h, v19.8h, v8.8h
  add v4.8h, v21.8h, v29.8h
  ldr q10, [x1, #192]
  mul v14.8h, v0.8h, v16.8h
  trn2 v21.4s, v4.4s, v12.4s
  ldr q2, [x1, #272]
  mul v25.8h, v21.8h, v13.8h
  mls v14.8h, v22.8h, v5.h[0]
  add v9.8h, v7.8h, v14.8h
  sub v22.8h, v7.8h, v14.8h
  trn2 v6.4s, v19.4s, v31.4s
  trn2 v26.4s, v9.4s, v22.4s
  trn1 v18.4s, v9.4s, v22.4s
  ldr q17, [x1, #256]
  trn1 v28.4s, v4.4s, v12.4s
  mul v1.8h, v6.8h, v17.8h
  ldr q24, [x1, #240]
  sqrdmulh v13.8h, v21.8h, v24.8h
  sub v0.8h, v3.8h, v11.8h
  ldr q29, [x1, #208]
  sqrdmulh v22.8h, v26.8h, v29.8h
  trn2 v23.4s, v30.4s, v0.4s
  mls v25.8h, v13.8h, v5.h[0]
  ldr q24, [x1, #160]
  mul v20.8h, v23.8h, v24.8h
  ldr q27, [x1, #176]
  sub v4.8h, v28.8h, v25.8h
  trn1 v15.4s, v30.4s, v0.4s
  sqrdmulh v8.8h, v23.8h, v27.8h
  mls v20.8h, v8.8h, v5.h[0]
  sub v14.8h, v15.8h, v20.8h
  sqrdmulh v11.8h, v6.8h, v2.8h
  add v9.8h, v28.8h, v25.8h
  zip1 v2.4s, v9.4s, v4.4s
  mul v24.8h, v26.8h, v10.8h
  mls v24.8h, v22.8h, v5.h[0]
  add v7.8h, v15.8h, v20.8h
  sub v6.8h, v18.8h, v24.8h
  mls v1.8h, v11.8h, v5.h[0]
  zip1 v5.4s, v7.4s, v14.4s
  add v13.8h, v18.8h, v24.8h
  zip1 v12.4s, v13.4s, v6.4s
  zip2 v11.4s, v13.4s, v6.4s
  trn1 v22.4s, v19.4s, v31.4s
  sub v27.8h, v22.8h, v1.8h
  add v0.8h, v22.8h, v1.8h
  zip2 v19.4s, v7.4s, v14.4s
  stp q5, q19, [x0]
  zip2 v29.4s, v9.4s, v4.4s
  stp q2, q29, [x0, #64]
  stp q12, q11, [x0, #32]
  zip2 v31.4s, v0.4s, v27.4s
  zip1 v28.4s, v0.4s, v27.4s
  stp q28, q31, [x0, #96]
  ldp d8, d9, [sp, #0]
  ldp d10, d11, [sp, #16]
  ldp d12, d13, [sp, #32]
  ldp d14, d15, [sp, #48]
  add sp, sp, #64
  .cfi_def_cfa 31, 0
  .cfi_restore 72
  .cfi_restore 73
  .cfi_restore 74
  .cfi_restore 75
  .cfi_restore 76
  .cfi_restore 77
  .cfi_restore 78
  .cfi_restore 79
  ret
FASTP_END fastpq_kem_to_order_neon

FASTP_TEXT fastpq_kem_to_factor_neon
/* The layers of Algorithm 9 on i3 to i0, as a factor. From halfwords with |x| <= 8817 to halfwords with |x| <= 17588. */
  .p2align 6
FASTP_LOCAL fastpq_kem_to_factor_neon
  sub sp, sp, #64
  .cfi_def_cfa 31, 64
  stp d8, d9, [sp, #0]
  stp d10, d11, [sp, #16]
  stp d12, d13, [sp, #32]
  stp d14, d15, [sp, #48]
  .cfi_offset 72, -64
  .cfi_offset 73, -56
  .cfi_offset 74, -48
  .cfi_offset 75, -40
  .cfi_offset 76, -32
  .cfi_offset 77, -24
  .cfi_offset 78, -16
  .cfi_offset 79, -8
  FASTP_ADR x2, Lkem_neon_to_factor_factors
  ldp q14, q9, [x1, #32]
  ldr q3, [x2]
  ldp q25, q8, [x1, #96]
  ldr q18, [x2, #80]
  ldp q12, q19, [x1, #64]
  sqrdmulh v4.8h, v9.8h, v3.h[1]
  sqrdmulh v23.8h, v25.8h, v3.h[3]
  ldr q2, [x2, #112]
  FASTP_ADR x8, Lkem_neon_to_factor
  ldr q5, [x8]
  mul v27.8h, v9.8h, v3.h[0]
  mls v27.8h, v4.8h, v5.h[0]
  mul v21.8h, v25.8h, v3.h[2]
  sqrdmulh v7.8h, v8.8h, v3.h[3]
  mls v21.8h, v23.8h, v5.h[0]
  ldp q28, q1, [x1]
  ldr q10, [x2, #16]
  sub v22.8h, v12.8h, v21.8h
  mul v16.8h, v8.8h, v3.h[2]
  mls v16.8h, v7.8h, v5.h[0]
  add v24.8h, v19.8h, v16.8h
  sqrdmulh v11.8h, v24.8h, v10.h[1]
  mul v0.8h, v24.8h, v10.h[0]
  add v15.8h, v12.8h, v21.8h
  mul v9.8h, v14.8h, v3.h[0]
  ldr q12, [x2, #128]
  mls v0.8h, v11.8h, v5.h[0]
  sub v13.8h, v15.8h, v0.8h
  add v4.8h, v1.8h, v27.8h
  sqrdmulh v26.8h, v14.8h, v3.h[1]
  sub v30.8h, v1.8h, v27.8h
  sqrdmulh v17.8h, v30.8h, v3.h[7]
  sqrdmulh v25.8h, v4.8h, v3.h[5]
  ldr q31, [x2, #96]
  mul v21.8h, v30.8h, v3.h[6]
  mul v6.8h, v4.8h, v3.h[4]
  add v0.8h, v15.8h, v0.8h
  trn2 v7.2d, v0.2d, v13.2d
  sub v20.8h, v19.8h, v16.8h
  ldr q27, [x2, #48]
  mls v21.8h, v17.8h, v5.h[0]
  mls v9.8h, v26.8h, v5.h[0]
  sub v24.8h, v28.8h, v9.8h
  trn1 v23.2d, v0.2d, v13.2d
  add v4.8h, v28.8h, v9.8h
  mov x4, #3
  add v15.8h, v24.8h, v21.8h
  mls v6.8h, v25.8h, v5.h[0]
  ldr q0, [x2, #32]
  add v19.8h, v4.8h, v6.8h
  sub v13.8h, v4.8h, v6.8h
  sqrdmulh v28.8h, v20.8h, v10.h[3]
  sub v1.8h, v24.8h, v21.8h
  trn2 v16.2d, v19.2d, v13.2d
  sqrdmulh v17.8h, v16.8h, v27.8h
  trn2 v11.2d, v15.2d, v1.2d
  mul v10.8h, v20.8h, v10.h[2]
  sqrdmulh v3.8h, v11.8h, v18.8h
  trn1 v13.2d, v19.2d, v13.2d
  mul v6.8h, v16.8h, v0.8h
  mls v10.8h, v28.8h, v5.h[0]
  sqrdmulh v8.8h, v7.8h, v2.8h
  ldr q30, [x2, #64]
  mul v29.8h, v11.8h, v30.8h
  sub v26.8h, v22.8h, v10.8h
  add v19.8h, v22.8h, v10.8h
  mul v24.8h, v7.8h, v31.8h
  trn2 v10.2d, v19.2d, v26.2d
  mls v6.8h, v17.8h, v5.h[0]
  ldr q20, [x2, #144]
  sqrdmulh v25.8h, v10.8h, v20.8h
  add v21.8h, v13.8h, v6.8h
  trn1 v28.2d, v19.2d, v26.2d
  mul v2.8h, v10.8h, v12.8h
  mls v2.8h, v25.8h, v5.h[0]
  trn1 v1.2d, v15.2d, v1.2d
  sub v25.8h, v13.8h, v6.8h
  mls v29.8h, v3.8h, v5.h[0]
  mls v24.8h, v8.8h, v5.h[0]
  .p2align 4
Lfastpq_kem_to_factor_neon_loop:
  add v26.8h, v1.8h, v29.8h
  ldr q9, [x2, #272]
  trn2 v0.4s, v21.4s, v25.4s
  ldr q4, [x2, #176]
  ldr q3, [x2, #416]
  ldp q12, q27, [x1, #224]
  sqrdmulh v18.8h, v27.8h, v3.h[3]
  sqrdmulh v15.8h, v0.8h, v4.8h
  ldp q16, q8, [x1, #160]
  ldr q13, [x2, #432]
  sub v14.8h, v1.8h, v29.8h
  mul v1.8h, v27.8h, v3.h[2]
  mls v1.8h, v18.8h, v5.h[0]
  ldr q10, [x2, #208]
  mul v19.8h, v12.8h, v3.h[2]
  add v4.8h, v28.8h, v2.8h
  add v31.8h, v23.8h, v24.8h
  mul v18.8h, v16.8h, v3.h[0]
  ldr q30, [x2, #240]
  sub v23.8h, v23.8h, v24.8h
  sqrdmulh v17.8h, v12.8h, v3.h[3]
  trn2 v27.4s, v26.4s, v14.4s
  mls v19.8h, v17.8h, v5.h[0]
  sqrdmulh v6.8h, v27.8h, v10.8h
  ldr q11, [x2, #192]
  ldp q12, q10, [x1, #192]
  sub v22.8h, v28.8h, v2.8h
  trn1 v20.4s, v21.4s, v25.4s
  sqrdmulh v25.8h, v8.8h, v3.h[1]
  mul v27.8h, v27.8h, v11.8h
  ldr q7, [x2, #224]
  mul v11.8h, v8.8h, v3.h[0]
  add v17.8h, v10.8h, v1.8h
  trn1 v28.4s, v26.4s, v14.4s
  sqrdmulh v26.8h, v17.8h, v13.h[1]
  mls v27.8h, v6.8h, v5.h[0]
  ldr q29, [x2, #256]
  trn2 v8.4s, v31.4s, v23.4s
  sub v6.8h, v28.8h, v27.8h
  sqrdmulh v16.8h, v16.8h, v3.h[1]
  sqrdmulh v21.8h, v8.8h, v30.8h
  add v28.8h, v28.8h, v27.8h
  sub v30.8h, v12.8h, v19.8h
  ldr q24, [x2, #160]
  mul v27.8h, v0.8h, v24.8h
  sub v10.8h, v10.8h, v1.8h
  mls v11.8h, v25.8h, v5.h[0]
  mul v2.8h, v8.8h, v7.8h
  ldp q24, q1, [x1, #128]
  trn2 v8.4s, v4.4s, v22.4s
  add v7.8h, v1.8h, v11.8h
  trn1 v25.4s, v4.4s, v22.4s
  sqrdmulh v4.8h, v8.8h, v9.8h
  mls v2.8h, v21.8h, v5.h[0]
  mls v18.8h, v16.8h, v5.h[0]
  trn2 v22.8h, v28.8h, v6.8h
  add v12.8h, v12.8h, v19.8h
  mul v19.8h, v10.8h, v13.h[2]
  trn1 v14.8h, v28.8h, v6.8h
  trn1 v0.4s, v31.4s, v23.4s
  mul v9.8h, v8.8h, v29.8h
  sqrdmulh v21.8h, v10.8h, v13.h[3]
  ldr q28, [x2, #336]
  mul v29.8h, v17.8h, v13.h[0]
  mls v9.8h, v4.8h, v5.h[0]
  sub v16.8h, v24.8h, v18.8h
  ldr q6, [x2, #288]
  mls v29.8h, v26.8h, v5.h[0]
  sub v17.8h, v12.8h, v29.8h
  sub v31.8h, v1.8h, v11.8h
  add x1, x1, #128
  sqrdmulh v11.8h, v7.8h, v3.h[5]
  sub v4.8h, v25.8h, v9.8h
  mls v27.8h, v15.8h, v5.h[0]
  mul v10.8h, v7.8h, v3.h[4]
  ldr q1, [x2, #368]
  add v15.8h, v0.8h, v2.8h
  sub v13.8h, v20.8h, v27.8h
  mls v19.8h, v21.8h, v5.h[0]
  sub v23.8h, v0.8h, v2.8h
  mls v10.8h, v11.8h, v5.h[0]
  stp q14, q22, [x0, #32]
  add v2.8h, v25.8h, v9.8h
  add v14.8h, v24.8h, v18.8h
  sqrdmulh v25.8h, v31.8h, v3.h[7]
  sub v18.8h, v14.8h, v10.8h
  add v26.8h, v20.8h, v27.8h
  add v0.8h, v12.8h, v29.8h
  trn2 v24.2d, v0.2d, v17.2d
  ldr q29, [x2, #352]
  trn2 v20.8h, v2.8h, v4.8h
  trn2 v7.8h, v26.8h, v13.8h
  ldr q21, [x2, #304]
  trn2 v8.8h, v15.8h, v23.8h
  sqrdmulh v1.8h, v8.8h, v1.8h
  trn1 v11.8h, v2.8h, v4.8h
  ldr q9, [x2, #448]
  sqrdmulh v21.8h, v7.8h, v21.8h
  mul v4.8h, v31.8h, v3.h[6]
  ldr q3, [x2, #512]
  trn1 v27.8h, v26.8h, v13.8h
  ldr q12, [x2, #320]
  mul v26.8h, v8.8h, v29.8h
  trn1 v23.8h, v15.8h, v23.8h
  add v15.8h, v14.8h, v10.8h
  ldr q29, [x2, #528]
  sqrdmulh v13.8h, v24.8h, v29.8h
  mul v2.8h, v7.8h, v6.8h
  ldr q6, [x2, #464]
  add v10.8h, v30.8h, v19.8h
  stp q23, q8, [x0, #96]
  ldr q31, [x2, #480]
  mls v4.8h, v25.8h, v5.h[0]
  ldr q23, [x2, #400]
  mls v2.8h, v21.8h, v5.h[0]
  trn2 v21.2d, v15.2d, v18.2d
  sqrdmulh v25.8h, v21.8h, v6.8h
  sub v30.8h, v30.8h, v19.8h
  sqrdmulh v19.8h, v20.8h, v23.8h
  mul v14.8h, v21.8h, v9.8h
  trn1 v23.2d, v0.2d, v17.2d
  ldr q8, [x2, #384]
  mul v21.8h, v20.8h, v8.8h
  trn2 v17.2d, v10.2d, v30.2d
  mul v24.8h, v24.8h, v3.8h
  sub v3.8h, v16.8h, v4.8h
  add v6.8h, v16.8h, v4.8h
  mls v26.8h, v1.8h, v5.h[0]
  mls v14.8h, v25.8h, v5.h[0]
  mls v21.8h, v19.8h, v5.h[0]
  ldr q9, [x2, #560]
  ldr q19, [x2, #496]
  trn2 v0.2d, v6.2d, v3.2d
  sqrdmulh v1.8h, v0.8h, v19.8h
  stp q11, q20, [x0, #128]
  trn1 v20.2d, v15.2d, v18.2d
  mul v16.8h, v22.8h, v12.8h
  mls v24.8h, v13.8h, v5.h[0]
  stp q26, q21, [x0, #160]
  add v21.8h, v20.8h, v14.8h
  sub v25.8h, v20.8h, v14.8h
  sqrdmulh v28.8h, v22.8h, v28.8h
  mul v29.8h, v0.8h, v31.8h
  ldr q0, [x2, #544]
  mls v16.8h, v28.8h, v5.h[0]
  stp q2, q16, [x0, #64]
  mls v29.8h, v1.8h, v5.h[0]
  stp q27, q7, [x0]
  add x0, x0, #192
  sqrdmulh v22.8h, v17.8h, v9.8h
  trn1 v28.2d, v10.2d, v30.2d
  mul v2.8h, v17.8h, v0.8h
  trn1 v1.2d, v6.2d, v3.2d
  mls v2.8h, v22.8h, v5.h[0]
  add x2, x2, #416
  subs x4, x4, #1
  b.ne Lfastpq_kem_to_factor_neon_loop
  ldr q10, [x2, #352]
  ldr q13, [x2, #320]
  ldr q31, [x2, #304]
  ldr q7, [x2, #400]
  ldr q4, [x2, #160]
  trn2 v30.4s, v21.4s, v25.4s
  ldr q0, [x2, #208]
  add v27.8h, v1.8h, v29.8h
  add v15.8h, v23.8h, v24.8h
  mul v11.8h, v30.8h, v4.8h
  sub v19.8h, v1.8h, v29.8h
  ldr q26, [x2, #336]
  ldr q1, [x2, #224]
  trn2 v18.4s, v27.4s, v19.4s
  ldr q22, [x2, #368]
  sub v3.8h, v23.8h, v24.8h
  sqrdmulh v17.8h, v18.8h, v0.8h
  trn2 v6.4s, v15.4s, v3.4s
  ldr q16, [x2, #192]
  mul v16.8h, v18.8h, v16.8h
  trn1 v8.4s, v27.4s, v19.4s
  mls v16.8h, v17.8h, v5.h[0]
  trn1 v14.4s, v15.4s, v3.4s
  sub v0.8h, v28.8h, v2.8h
  ldr q15, [x2, #240]
  ldr q24, [x2, #272]
  ldr q9, [x2, #256]
  add v2.8h, v28.8h, v2.8h
  trn2 v23.4s, v2.4s, v0.4s
  mul v18.8h, v23.8h, v9.8h
  sqrdmulh v19.8h, v23.8h, v24.8h
  mls v18.8h, v19.8h, v5.h[0]
  add v27.8h, v8.8h, v16.8h
  trn1 v9.4s, v2.4s, v0.4s
  trn1 v12.4s, v21.4s, v25.4s
  add v0.8h, v9.8h, v18.8h
  sub v17.8h, v9.8h, v18.8h
  sub v20.8h, v8.8h, v16.8h
  mul v1.8h, v6.8h, v1.8h
  sqrdmulh v3.8h, v6.8h, v15.8h
  mls v1.8h, v3.8h, v5.h[0]
  sub v16.8h, v14.8h, v1.8h
  add v8.8h, v14.8h, v1.8h
  trn2 v24.8h, v8.8h, v16.8h
  mul v10.8h, v24.8h, v10.8h
  ldr q25, [x2, #176]
  sqrdmulh v30.8h, v30.8h, v25.8h
  trn1 v21.8h, v8.8h, v16.8h
  trn2 v4.8h, v0.8h, v17.8h
  sqrdmulh v15.8h, v4.8h, v7.8h
  mls v11.8h, v30.8h, v5.h[0]
  trn2 v8.8h, v27.8h, v20.8h
  sqrdmulh v2.8h, v8.8h, v26.8h
  trn1 v1.8h, v27.8h, v20.8h
  sqrdmulh v22.8h, v24.8h, v22.8h
  ldr q3, [x2, #288]
  trn1 v14.8h, v0.8h, v17.8h
  mul v25.8h, v8.8h, v13.8h
  mls v25.8h, v2.8h, v5.h[0]
  stp q21, q24, [x0, #96]
  stp q1, q8, [x0, #32]
  ldr q18, [x2, #384]
  mul v30.8h, v4.8h, v18.8h
  add v19.8h, v12.8h, v11.8h
  mls v30.8h, v15.8h, v5.h[0]
  stp q14, q4, [x0, #128]
  sub v12.8h, v12.8h, v11.8h
  trn2 v23.8h, v19.8h, v12.8h
  sqrdmulh v16.8h, v23.8h, v31.8h
  mul v4.8h, v23.8h, v3.8h
  mls v10.8h, v22.8h, v5.h[0]
  trn1 v14.8h, v19.8h, v12.8h
  mls v4.8h, v16.8h, v5.h[0]
  stp q4, q25, [x0, #64]
  stp q10, q30, [x0, #160]
  stp q14, q23, [x0]
  ldp d8, d9, [sp, #0]
  ldp d10, d11, [sp, #16]
  ldp d12, d13, [sp, #32]
  ldp d14, d15, [sp, #48]
  add sp, sp, #64
  .cfi_def_cfa 31, 0
  .cfi_restore 72
  .cfi_restore 73
  .cfi_restore 74
  .cfi_restore 75
  .cfi_restore 76
  .cfi_restore 77
  .cfi_restore 78
  .cfi_restore 79
  ret
FASTP_END fastpq_kem_to_factor_neon

FASTP_TEXT fastpq_kem_prepare_neon
/* The factor of an NTT in FIPS order, with |x| <= 17600. */
  .p2align 6
FASTP_LOCAL fastpq_kem_prepare_neon
  FASTP_ADR x13, Lkem_neon_prepare
  FASTP_ADR x3, Lkem_neon_prepare_factors
  ldr q0, [x13]
  mov x4, #4
  .p2align 4
Lfastpq_kem_prepare_neon_loop:
  ldp q23, q17, [x1, #32]
  ldp q2, q31, [x1, #64]
  ldp q16, q22, [x1]
  uzp2 v26.8h, v23.8h, v17.8h
  ldr q21, [x3]
  uzp1 v4.8h, v23.8h, v17.8h
  uzp2 v7.8h, v2.8h, v31.8h
  ldr q5, [x3, #48]
  sqrdmulh v24.8h, v26.8h, v5.8h
  ldr q3, [x3, #32]
  mul v27.8h, v26.8h, v3.8h
  ldr q29, [x3, #16]
  uzp2 v19.8h, v16.8h, v22.8h
  sqrdmulh v5.8h, v19.8h, v29.8h
  ldp q30, q20, [x1, #96]
  uzp2 v17.8h, v30.8h, v20.8h
  mul v29.8h, v19.8h, v21.8h
  ldr q18, [x3, #80]
  ldr q23, [x3, #112]
  stp q4, q26, [x0, #32]
  sqrdmulh v1.8h, v7.8h, v18.8h
  add x1, x1, #128
  uzp1 v16.8h, v16.8h, v22.8h
  sqrdmulh v26.8h, v17.8h, v23.8h
  uzp1 v3.8h, v2.8h, v31.8h
  uzp1 v22.8h, v30.8h, v20.8h
  mls v29.8h, v5.8h, v0.h[0]
  ldr q4, [x3, #96]
  mul v2.8h, v17.8h, v4.8h
  stp q16, q19, [x0]
  ldr q20, [x3, #64]
  mls v2.8h, v26.8h, v0.h[0]
  mls v27.8h, v24.8h, v0.h[0]
  stp q29, q27, [x0, #64]
  add x3, x3, #128
  stp q22, q17, [x0, #128]
  mul v23.8h, v7.8h, v20.8h
  mls v23.8h, v1.8h, v0.h[0]
  stp q23, q2, [x0, #160]
  stp q3, q7, [x0, #96]
  add x0, x0, #192
  subs x4, x4, #1
  b.ne Lfastpq_kem_prepare_neon_loop
  ret
FASTP_END fastpq_kem_prepare_neon

FASTP_TEXT fastpq_kem_row2_neon
/* A row of 2 products and four layers of the inverse NTT, times 2^-16. For 0 <= a < 4096 and factors with |x| <= 17600, the results satisfy |x| <= 18704. */
  .p2align 6
FASTP_LOCAL fastpq_kem_row2_neon
  sub sp, sp, #48
  .cfi_def_cfa 31, 48
  stp d8, d9, [sp, #0]
  stp d10, d11, [sp, #16]
  stp d12, d13, [sp, #32]
  .cfi_offset 72, -48
  .cfi_offset 73, -40
  .cfi_offset 74, -32
  .cfi_offset 75, -24
  .cfi_offset 76, -16
  .cfi_offset 77, -8
  add x4, x2, #1024
  add x3, x1, #576
  ldp q3, q22, [x3, #-544]
  ldp q26, q16, [x3, #32]
  uzp1 v9.8h, v3.8h, v22.8h
  ldp q17, q1, [x4, #-1024]
  FASTP_ADR x16, Lkem_neon_row2
  uzp2 v3.8h, v3.8h, v22.8h
  ldp q4, q13, [x4]
  mov x7, #7
  ldp q18, q10, [x4, #-992]
  ldp q27, q8, [x3, #-576]
  smull2 v20.4s, v9.8h, v10.8h
  ldp q5, q23, [x4, #-960]
  uzp1 v19.8h, v27.8h, v8.8h
  smull2 v11.4s, v19.8h, v1.8h
  smull v12.4s, v9.4h, v10.4h
  ldp q7, q24, [x3]
  smull v1.4s, v19.4h, v1.4h
  smull v21.4s, v19.4h, v17.4h
  smlal v12.4s, v3.4h, v18.4h
  smull2 v29.4s, v19.8h, v17.8h
  uzp2 v30.8h, v27.8h, v8.8h
  smull v28.4s, v9.4h, v18.4h
  smlal v28.4s, v3.4h, v23.4h
  uzp2 v8.8h, v7.8h, v24.8h
  ldr q0, [x16]
  smull2 v25.4s, v9.8h, v18.8h
  smlal v1.4s, v30.4h, v17.4h
  smlal v21.4s, v30.4h, v5.4h
  uzp1 v6.8h, v7.8h, v24.8h
  smlal v1.4s, v6.4h, v13.4h
  smlal2 v29.4s, v30.8h, v5.8h
  smlal2 v29.4s, v6.8h, v4.8h
  smlal v21.4s, v6.4h, v4.4h
  smlal2 v25.4s, v3.8h, v23.8h
  ldp q10, q23, [x4, #32]
  uzp1 v9.8h, v26.8h, v16.8h
  smlal2 v11.4s, v30.8h, v17.8h
  smlal v1.4s, v8.4h, v4.4h
  smlal2 v11.4s, v6.8h, v13.8h
  uzp2 v31.8h, v26.8h, v16.8h
  smlal2 v11.4s, v8.8h, v4.8h
  ldp q22, q17, [x4, #64]
  smlal2 v29.4s, v8.8h, v22.8h
  smlal v21.4s, v8.4h, v22.4h
  uzp1 v6.8h, v21.8h, v1.8h
  mul v24.8h, v6.8h, v0.h[1]
  smlal2 v25.4s, v9.8h, v10.8h
  smlal2 v25.4s, v31.8h, v17.8h
  smlal v28.4s, v9.4h, v10.4h
  smlal v21.4s, v24.4h, v0.h[0]
  smlal v12.4s, v9.4h, v23.4h
  smlal v12.4s, v31.4h, v10.4h
  smlal v28.4s, v31.4h, v17.4h
  smlal2 v20.4s, v3.8h, v18.8h
  smlal2 v20.4s, v9.8h, v23.8h
  uzp1 v13.8h, v29.8h, v11.8h
  smlal2 v20.4s, v31.8h, v10.8h
  uzp1 v8.8h, v25.8h, v20.8h
  uzp1 v2.8h, v28.8h, v12.8h
  mul v22.8h, v8.8h, v0.h[1]
  smlal v25.4s, v22.4h, v0.h[0]
  mul v7.8h, v2.8h, v0.h[1]
  mul v3.8h, v13.8h, v0.h[1]
  smlal2 v11.4s, v3.8h, v0.h[0]
  smlal2 v20.4s, v22.8h, v0.h[0]
  smlal v29.4s, v3.4h, v0.h[0]
  trn2 v19.8h, v29.8h, v11.8h
  trn2 v27.8h, v25.8h, v20.8h
  FASTP_ADR x6, Lkem_neon_row2_factors
  smlal2 v12.4s, v7.8h, v0.h[0]
  smlal v28.4s, v7.4h, v0.h[0]
  smlal2 v1.4s, v24.8h, v0.h[0]
  trn2 v30.8h, v21.8h, v1.8h
  trn2 v6.8h, v28.8h, v12.8h
  .p2align 4
Lfastpq_kem_row2_neon_loop:
  trn2 v25.4s, v30.4s, v19.4s
  trn2 v17.4s, v6.4s, v27.4s
  ldp q5, q11, [x4, #-896]
  ldp q8, q18, [x3, #-512]
  uzp1 v9.8h, v8.8h, v18.8h
  uzp2 v10.8h, v8.8h, v18.8h
  ldp q29, q3, [x4, #-928]
  ldp q20, q18, [x4, #-864]
  smull2 v21.4s, v9.8h, v3.8h
  ldp q4, q31, [x3, #-480]
  smull v26.4s, v9.4h, v29.4h
  smull v22.4s, v9.4h, v3.4h
  uzp1 v16.8h, v4.8h, v31.8h
  smlal v26.4s, v10.4h, v20.4h
  uzp2 v4.8h, v4.8h, v31.8h
  ldr q2, [x6, #16]
  trn1 v12.4s, v6.4s, v27.4s
  smull2 v6.4s, v9.8h, v29.8h
  smull v28.4s, v16.4h, v5.4h
  trn1 v8.4s, v30.4s, v19.4s
  ldp q19, q1, [x4, #96]
  ldr q24, [x6]
  sub v13.8h, v8.8h, v25.8h
  ldp q7, q23, [x3, #64]
  smull2 v31.4s, v16.8h, v5.8h
  add v30.8h, v8.8h, v25.8h
  smlal2 v21.4s, v10.8h, v29.8h
  smull2 v3.4s, v16.8h, v11.8h
  uzp1 v27.8h, v7.8h, v23.8h
  smlal2 v3.4s, v4.8h, v5.8h
  trn2 v25.2d, v30.2d, v13.2d
  sqrdmulh v9.8h, v25.8h, v2.8h
  smull v11.4s, v16.4h, v11.4h
  sub v16.8h, v12.8h, v17.8h
  smlal2 v6.4s, v10.8h, v20.8h
  mul v20.8h, v25.8h, v24.8h
  uzp2 v7.8h, v7.8h, v23.8h
  smlal v22.4s, v10.4h, v29.4h
  mls v20.8h, v9.8h, v0.h[0]
  smlal v28.4s, v4.4h, v18.4h
  trn1 v9.2d, v30.2d, v13.2d
  smlal v26.4s, v27.4h, v19.4h
  add v8.8h, v12.8h, v17.8h
  ldp q17, q25, [x4, #160]
  trn2 v29.2d, v8.2d, v16.2d
  sqrdmulh v30.8h, v29.8h, v2.8h
  smlal2 v21.4s, v27.8h, v1.8h
  ldp q10, q13, [x3, #96]
  uzp2 v12.8h, v10.8h, v13.8h
  smlal v26.4s, v7.4h, v17.4h
  smlal v22.4s, v27.4h, v1.4h
  trn1 v1.2d, v8.2d, v16.2d
  uzp1 v10.8h, v10.8h, v13.8h
  ldr q16, [x6, #32]
  mul v23.8h, v29.8h, v24.8h
  mls v23.8h, v30.8h, v0.h[0]
  sub v8.8h, v1.8h, v23.8h
  smlal2 v21.4s, v7.8h, v19.8h
  add v30.8h, v1.8h, v23.8h
  smlal2 v6.4s, v27.8h, v19.8h
  smlal v22.4s, v7.4h, v19.4h
  smlal2 v31.4s, v4.8h, v18.8h
  smlal v11.4s, v4.4h, v5.4h
  ldp q24, q29, [x4, #128]
  smlal2 v31.4s, v10.8h, v24.8h
  smlal v11.4s, v10.4h, v29.4h
  ldr q18, [x6, #48]
  smlal v28.4s, v10.4h, v24.4h
  uzp2 v23.4s, v30.4s, v8.4s
  mul v5.8h, v23.8h, v16.8h
  sqrdmulh v27.8h, v23.8h, v18.8h
  uzp1 v19.8h, v26.8h, v22.8h
  smlal2 v6.4s, v7.8h, v17.8h
  smlal v11.4s, v12.4h, v24.4h
  add v13.8h, v9.8h, v20.8h
  ldr q4, [x6, #96]
  sub v9.8h, v9.8h, v20.8h
  smlal v28.4s, v12.4h, v25.4h
  mls v5.8h, v27.8h, v0.h[0]
  uzp1 v2.8h, v28.8h, v11.8h
  uzp1 v1.8h, v6.8h, v21.8h
  mul v19.8h, v19.8h, v0.h[1]
  smlal2 v3.4s, v10.8h, v29.8h
  mul v1.8h, v1.8h, v0.h[1]
  uzp2 v23.4s, v13.4s, v9.4s
  smlal2 v21.4s, v1.8h, v0.h[0]
  add x4, x4, #96
  uzp1 v7.4s, v30.4s, v8.4s
  smlal2 v22.4s, v19.8h, v0.h[0]
  add v20.8h, v7.8h, v5.8h
  smlal v6.4s, v1.4h, v0.h[0]
  smlal v26.4s, v19.4h, v0.h[0]
  trn2 v19.8h, v6.8h, v21.8h
  trn2 v30.8h, v26.8h, v22.8h
  smlal2 v31.4s, v12.8h, v25.8h
  smlal2 v3.4s, v12.8h, v24.8h
  uzp1 v17.8h, v31.8h, v3.8h
  mul v27.8h, v17.8h, v0.h[1]
  sub v7.8h, v7.8h, v5.8h
  smlal v31.4s, v27.4h, v0.h[0]
  sqrdmulh v12.8h, v23.8h, v18.8h
  smlal2 v3.4s, v27.8h, v0.h[0]
  mul v25.8h, v23.8h, v16.8h
  mls v25.8h, v12.8h, v0.h[0]
  ldr q17, [x6, #112]
  uzp1 v13.4s, v13.4s, v9.4s
  sub v22.8h, v13.8h, v25.8h
  ldr q21, [x6, #64]
  mul v26.8h, v2.8h, v0.h[1]
  add v2.8h, v13.8h, v25.8h
  smlal v28.4s, v26.4h, v0.h[0]
  smlal2 v11.4s, v26.8h, v0.h[0]
  trn2 v6.8h, v28.8h, v11.8h
  sqrdmulh v16.8h, v7.8h, v17.8h
  add x3, x3, #64
  trn2 v27.8h, v31.8h, v3.8h
  mul v13.8h, v7.8h, v4.8h
  mls v13.8h, v16.8h, v0.h[0]
  sub v12.8h, v22.8h, v13.8h
  mul v29.8h, v20.8h, v21.8h
  ldr q10, [x6, #80]
  sqrdmulh v20.8h, v20.8h, v10.8h
  add v9.8h, v22.8h, v13.8h
  mls v29.8h, v20.8h, v0.h[0]
  sub v1.8h, v2.8h, v29.8h
  add v28.8h, v2.8h, v29.8h
  stp q1, q12, [x0, #32]
  stp q28, q9, [x0]
  add x0, x0, #64
  subs x7, x7, #1
  b.ne Lfastpq_kem_row2_neon_loop
  trn1 v25.4s, v6.4s, v27.4s
  trn2 v4.4s, v6.4s, v27.4s
  add v12.8h, v25.8h, v4.8h
  ldr q11, [x6, #48]
  ldr q20, [x6, #32]
  ldr q17, [x6, #64]
  trn1 v5.4s, v30.4s, v19.4s
  trn2 v13.4s, v30.4s, v19.4s
  sub v28.8h, v25.8h, v4.8h
  sub v10.8h, v5.8h, v13.8h
  trn2 v22.2d, v12.2d, v28.2d
  add v31.8h, v5.8h, v13.8h
  ldr q3, [x6]
  ldr q18, [x6, #112]
  mul v1.8h, v22.8h, v3.8h
  trn1 v19.2d, v12.2d, v28.2d
  trn2 v23.2d, v31.2d, v10.2d
  ldr q29, [x6, #16]
  sqrdmulh v2.8h, v22.8h, v29.8h
  sqrdmulh v6.8h, v23.8h, v29.8h
  mls v1.8h, v2.8h, v0.h[0]
  add v22.8h, v19.8h, v1.8h
  sub v24.8h, v19.8h, v1.8h
  uzp2 v13.4s, v22.4s, v24.4s
  ldr q16, [x6, #80]
  uzp1 v30.4s, v22.4s, v24.4s
  sqrdmulh v2.8h, v13.8h, v11.8h
  trn1 v4.2d, v31.2d, v10.2d
  mul v26.8h, v23.8h, v3.8h
  mls v26.8h, v6.8h, v0.h[0]
  add v29.8h, v4.8h, v26.8h
  sub v3.8h, v4.8h, v26.8h
  uzp2 v23.4s, v29.4s, v3.4s
  mul v24.8h, v13.8h, v20.8h
  mls v24.8h, v2.8h, v0.h[0]
  add v28.8h, v30.8h, v24.8h
  mul v6.8h, v28.8h, v17.8h
  sqrdmulh v9.8h, v23.8h, v11.8h
  sqrdmulh v22.8h, v28.8h, v16.8h
  ldr q12, [x6, #96]
  uzp1 v13.4s, v29.4s, v3.4s
  mul v26.8h, v23.8h, v20.8h
  mls v26.8h, v9.8h, v0.h[0]
  add v27.8h, v13.8h, v26.8h
  sub v1.8h, v13.8h, v26.8h
  mls v6.8h, v22.8h, v0.h[0]
  sub v9.8h, v30.8h, v24.8h
  mul v5.8h, v9.8h, v12.8h
  sqrdmulh v8.8h, v9.8h, v18.8h
  sub v22.8h, v27.8h, v6.8h
  add v29.8h, v27.8h, v6.8h
  mls v5.8h, v8.8h, v0.h[0]
  sub v20.8h, v1.8h, v5.8h
  stp q22, q20, [x0, #32]
  add v9.8h, v1.8h, v5.8h
  stp q29, q9, [x0]
  ldp d8, d9, [sp, #0]
  ldp d10, d11, [sp, #16]
  ldp d12, d13, [sp, #32]
  add sp, sp, #48
  .cfi_def_cfa 31, 0
  .cfi_restore 72
  .cfi_restore 73
  .cfi_restore 74
  .cfi_restore 75
  .cfi_restore 76
  .cfi_restore 77
  ret
FASTP_END fastpq_kem_row2_neon

FASTP_TEXT fastpq_kem_row3_neon
/* A row of 3 products and four layers of the inverse NTT, times 2^-16. For 0 <= a < 4096 and factors with |x| <= 17600, the results satisfy |x| <= 23594. */
  .p2align 6
FASTP_LOCAL fastpq_kem_row3_neon
  sub sp, sp, #64
  .cfi_def_cfa 31, 64
  stp d8, d9, [sp, #0]
  stp d10, d11, [sp, #16]
  stp d12, d13, [sp, #32]
  stp d14, d15, [sp, #48]
  .cfi_offset 72, -64
  .cfi_offset 73, -56
  .cfi_offset 74, -48
  .cfi_offset 75, -40
  .cfi_offset 76, -32
  .cfi_offset 77, -24
  .cfi_offset 78, -16
  .cfi_offset 79, -8
  FASTP_ADR x11, Lkem_neon_row3
  add x3, x1, #576
  ldp q26, q3, [x3, #-576]
  ldp q0, q10, [x3, #32]
  ldp q2, q8, [x3, #-544]
  uzp1 v16.8h, v2.8h, v8.8h
  add x4, x2, #1024
  uzp1 v11.8h, v26.8h, v3.8h
  ldp q18, q14, [x4, #-1024]
  smull v29.4s, v11.4h, v14.4h
  ldp q21, q20, [x3]
  smull v17.4s, v11.4h, v18.4h
  ldp q13, q22, [x4, #-992]
  ldp q5, q27, [x3, #576]
  uzp1 v28.8h, v5.8h, v27.8h
  smull2 v15.4s, v11.8h, v14.8h
  uzp2 v6.8h, v26.8h, v3.8h
  add x7, x4, #2048
  uzp1 v7.8h, v21.8h, v20.8h
  uzp2 v9.8h, v21.8h, v20.8h
  ldp q12, q1, [x4]
  smull v25.4s, v16.4h, v22.4h
  ldp q20, q19, [x3, #608]
  smlal2 v15.4s, v6.8h, v18.8h
  uzp2 v2.8h, v2.8h, v8.8h
  smlal v25.4s, v2.4h, v13.4h
  smull2 v31.4s, v16.8h, v13.8h
  smlal2 v15.4s, v7.8h, v1.8h
  ldp q14, q30, [x4, #-960]
  uzp2 v3.8h, v20.8h, v19.8h
  uzp1 v21.8h, v0.8h, v10.8h
  smull2 v26.4s, v11.8h, v18.8h
  ldp q11, q23, [x4, #32]
  smlal2 v26.4s, v6.8h, v14.8h
  uzp2 v24.8h, v5.8h, v27.8h
  smlal v17.4s, v6.4h, v14.4h
  ldp q14, q4, [x4, #64]
  smlal v17.4s, v7.4h, v12.4h
  uzp1 v5.8h, v20.8h, v19.8h
  uzp2 v10.8h, v0.8h, v10.8h
  smlal v17.4s, v9.4h, v14.4h
  smull2 v27.4s, v16.8h, v22.8h
  smlal v29.4s, v6.4h, v18.4h
  smlal2 v31.4s, v2.8h, v30.8h
  FASTP_ADR x6, Lkem_neon_row3_factors
  smull v8.4s, v16.4h, v13.4h
  ldp q16, q6, [x7, #-1024]
  smlal v8.4s, v2.4h, v30.4h
  smlal v25.4s, v21.4h, v23.4h
  smlal2 v26.4s, v7.8h, v12.8h
  smlal2 v26.4s, v9.8h, v14.8h
  smlal2 v27.4s, v2.8h, v13.8h
  smlal2 v27.4s, v21.8h, v23.8h
  smlal2 v27.4s, v10.8h, v11.8h
  ldp q18, q22, [x7, #-960]
  smlal v25.4s, v10.4h, v11.4h
  ldp q19, q20, [x7, #-992]
  smlal2 v31.4s, v21.8h, v11.8h
  smlal v25.4s, v5.4h, v20.4h
  smlal v29.4s, v7.4h, v1.4h
  smlal v29.4s, v9.4h, v12.4h
  smlal v29.4s, v28.4h, v6.4h
  smlal v29.4s, v24.4h, v16.4h
  smlal2 v27.4s, v5.8h, v20.8h
  smlal v8.4s, v21.4h, v11.4h
  smlal v25.4s, v3.4h, v19.4h
  smlal2 v27.4s, v3.8h, v19.8h
  smlal2 v15.4s, v9.8h, v12.8h
  smlal v8.4s, v10.4h, v4.4h
  smlal v17.4s, v28.4h, v16.4h
  smlal v17.4s, v24.4h, v18.4h
  smlal v8.4s, v5.4h, v19.4h
  smlal v8.4s, v3.4h, v22.4h
  uzp1 v7.8h, v8.8h, v25.8h
  ldr q0, [x11]
  mul v7.8h, v7.8h, v0.h[1]
  smlal2 v31.4s, v10.8h, v4.8h
  smlal2 v26.4s, v28.8h, v16.8h
  smlal2 v26.4s, v24.8h, v18.8h
  smlal2 v15.4s, v28.8h, v6.8h
  smlal2 v15.4s, v24.8h, v16.8h
  uzp1 v16.8h, v26.8h, v15.8h
  uzp1 v20.8h, v17.8h, v29.8h
  mul v16.8h, v16.8h, v0.h[1]
  smlal v26.4s, v16.4h, v0.h[0]
  smlal2 v31.4s, v5.8h, v19.8h
  smlal2 v31.4s, v3.8h, v22.8h
  mul v18.8h, v20.8h, v0.h[1]
  smlal2 v29.4s, v18.8h, v0.h[0]
  smlal v8.4s, v7.4h, v0.h[0]
  smlal2 v25.4s, v7.8h, v0.h[0]
  trn2 v6.8h, v8.8h, v25.8h
  uzp1 v14.8h, v31.8h, v27.8h
  smlal2 v15.4s, v16.8h, v0.h[0]
  mul v1.8h, v14.8h, v0.h[1]
  smlal v31.4s, v1.4h, v0.h[0]
  smlal v17.4s, v18.4h, v0.h[0]
  trn2 v30.8h, v17.8h, v29.8h
  trn2 v19.8h, v26.8h, v15.8h
  smlal2 v27.4s, v1.8h, v0.h[0]
  trn2 v27.8h, v31.8h, v27.8h
  mov x8, #7
  .p2align 4
Lfastpq_kem_row3_neon_loop:
  ldp q4, q3, [x3, #-512]
  ldp q7, q31, [x4, #-928]
  ldp q25, q28, [x4, #96]
  ldp q2, q15, [x3, #-480]
  uzp2 v9.8h, v2.8h, v15.8h
  ldr q22, [x6, #16]
  ldp q17, q14, [x4, #-896]
  uzp1 v1.8h, v2.8h, v15.8h
  smull2 v20.4s, v1.8h, v14.8h
  smull2 v8.4s, v1.8h, v17.8h
  uzp1 v26.8h, v4.8h, v3.8h
  smull v23.4s, v1.4h, v14.4h
  smull2 v16.4s, v26.8h, v7.8h
  ldp q24, q18, [x3, #64]
  uzp1 v12.8h, v24.8h, v18.8h
  ldr q5, [x6, #32]
  uzp2 v15.8h, v24.8h, v18.8h
  smull v13.4s, v26.4h, v31.4h
  ldr q24, [x6]
  trn2 v11.4s, v6.4s, v27.4s
  smull2 v29.4s, v26.8h, v31.8h
  uzp2 v14.8h, v4.8h, v3.8h
  smlal2 v20.4s, v9.8h, v17.8h
  smlal2 v29.4s, v14.8h, v7.8h
  trn1 v27.4s, v6.4s, v27.4s
  smull v6.4s, v26.4h, v7.4h
  ldp q10, q26, [x4, #-864]
  add v21.8h, v27.8h, v11.8h
  smlal v23.4s, v9.4h, v17.4h
  smlal2 v8.4s, v9.8h, v26.8h
  smlal v13.4s, v14.4h, v7.4h
  sub v7.8h, v27.8h, v11.8h
  trn2 v2.2d, v21.2d, v7.2d
  mul v11.8h, v2.8h, v24.8h
  trn1 v4.4s, v30.4s, v19.4s
  smlal v6.4s, v14.4h, v10.4h
  trn1 v27.2d, v21.2d, v7.2d
  smlal v6.4s, v12.4h, v25.4h
  trn2 v3.4s, v30.4s, v19.4s
  smull v7.4s, v1.4h, v17.4h
  sub v19.8h, v4.8h, v3.8h
  ldp q18, q17, [x3, #96]
  add v31.8h, v4.8h, v3.8h
  smlal v7.4s, v9.4h, v26.4h
  sqrdmulh v26.8h, v2.8h, v22.8h
  trn2 v30.2d, v31.2d, v19.2d
  uzp1 v3.8h, v18.8h, v17.8h
  mul v9.8h, v30.8h, v24.8h
  smlal2 v29.4s, v12.8h, v28.8h
  mls v11.8h, v26.8h, v0.h[0]
  smlal2 v16.4s, v14.8h, v10.8h
  sub v4.8h, v27.8h, v11.8h
  ldr q21, [x6, #48]
  sqrdmulh v30.8h, v30.8h, v22.8h
  mls v9.8h, v30.8h, v0.h[0]
  ldp q1, q24, [x7, #-928]
  uzp2 v17.8h, v18.8h, v17.8h
  add v22.8h, v27.8h, v11.8h
  trn1 v27.2d, v31.2d, v19.2d
  ldp q18, q11, [x4, #128]
  smlal v23.4s, v3.4h, v11.4h
  smlal2 v20.4s, v3.8h, v11.8h
  uzp1 v10.4s, v22.4s, v4.4s
  ldp q30, q11, [x3, #640]
  smlal2 v8.4s, v3.8h, v18.8h
  uzp2 v14.4s, v22.4s, v4.4s
  smlal v7.4s, v3.4h, v18.4h
  ldp q31, q22, [x4, #160]
  smlal2 v16.4s, v12.8h, v25.8h
  smlal v7.4s, v17.4h, v22.4h
  uzp1 v3.8h, v30.8h, v11.8h
  uzp2 v19.8h, v30.8h, v11.8h
  smlal2 v29.4s, v15.8h, v25.8h
  mul v26.8h, v14.8h, v5.8h
  ldp q11, q30, [x3, #672]
  smlal v13.4s, v12.4h, v28.4h
  sub v2.8h, v27.8h, v9.8h
  add v12.8h, v27.8h, v9.8h
  smlal2 v20.4s, v17.8h, v18.8h
  uzp2 v4.4s, v12.4s, v2.4s
  mul v27.8h, v4.8h, v5.8h
  uzp2 v5.8h, v11.8h, v30.8h
  sqrdmulh v14.8h, v14.8h, v21.8h
  smlal v13.4s, v15.4h, v25.4h
  uzp1 v28.4s, v12.4s, v2.4s
  smlal v6.4s, v15.4h, v31.4h
  smlal2 v16.4s, v15.8h, v31.8h
  ldr q12, [x6, #80]
  sqrdmulh v21.8h, v4.8h, v21.8h
  mls v27.8h, v21.8h, v0.h[0]
  smlal v13.4s, v3.4h, v24.4h
  uzp1 v30.8h, v11.8h, v30.8h
  smlal v23.4s, v17.4h, v18.4h
  smlal2 v8.4s, v17.8h, v22.8h
  ldp q2, q31, [x7, #-896]
  add v21.8h, v28.8h, v27.8h
  mls v26.8h, v14.8h, v0.h[0]
  ldr q9, [x6, #96]
  add v15.8h, v10.8h, v26.8h
  ldr q4, [x6, #64]
  smlal v7.4s, v30.4h, v2.4h
  smlal2 v20.4s, v30.8h, v31.8h
  sub v26.8h, v10.8h, v26.8h
  mul v11.8h, v26.8h, v9.8h
  mul v22.8h, v15.8h, v4.8h
  smlal2 v29.4s, v3.8h, v24.8h
  sub v28.8h, v28.8h, v27.8h
  ldp q14, q24, [x7, #-864]
  ldr q17, [x6, #112]
  smlal2 v8.4s, v30.8h, v2.8h
  sqrdmulh v18.8h, v26.8h, v17.8h
  smlal v6.4s, v3.4h, v1.4h
  smlal2 v8.4s, v5.8h, v24.8h
  add x7, x7, #96
  mls v11.8h, v18.8h, v0.h[0]
  add v17.8h, v28.8h, v11.8h
  smlal v13.4s, v19.4h, v1.4h
  smlal v6.4s, v19.4h, v14.4h
  smlal v7.4s, v5.4h, v24.4h
  smlal2 v20.4s, v5.8h, v2.8h
  uzp1 v24.8h, v8.8h, v20.8h
  smlal v23.4s, v30.4h, v31.4h
  smlal v23.4s, v5.4h, v2.4h
  sqrdmulh v9.8h, v15.8h, v12.8h
  uzp1 v30.8h, v7.8h, v23.8h
  mul v10.8h, v30.8h, v0.h[1]
  mls v22.8h, v9.8h, v0.h[0]
  sub v2.8h, v21.8h, v22.8h
  add x4, x4, #96
  smlal2 v29.4s, v19.8h, v1.8h
  uzp1 v4.8h, v6.8h, v13.8h
  mul v15.8h, v4.8h, v0.h[1]
  smlal2 v16.4s, v3.8h, v1.8h
  smlal2 v23.4s, v10.8h, v0.h[0]
  mul v3.8h, v24.8h, v0.h[1]
  sub v27.8h, v28.8h, v11.8h
  stp q2, q27, [x0, #32]
  smlal2 v16.4s, v19.8h, v14.8h
  smlal v7.4s, v10.4h, v0.h[0]
  uzp1 v12.8h, v16.8h, v29.8h
  mul v31.8h, v12.8h, v0.h[1]
  smlal v16.4s, v31.4h, v0.h[0]
  smlal2 v29.4s, v31.8h, v0.h[0]
  add v26.8h, v21.8h, v22.8h
  stp q26, q17, [x0]
  smlal v6.4s, v15.4h, v0.h[0]
  add x3, x3, #64
  smlal2 v13.4s, v15.8h, v0.h[0]
  trn2 v30.8h, v6.8h, v13.8h
  smlal v8.4s, v3.4h, v0.h[0]
  trn2 v6.8h, v7.8h, v23.8h
  smlal2 v20.4s, v3.8h, v0.h[0]
  trn2 v27.8h, v8.8h, v20.8h
  add x0, x0, #64
  trn2 v19.8h, v16.8h, v29.8h
  subs x8, x8, #1
  b.ne Lfastpq_kem_row3_neon_loop
  ldr q15, [x6, #96]
  ldr q10, [x6, #64]
  trn2 v29.4s, v30.4s, v19.4s
  trn2 v8.4s, v6.4s, v27.4s
  trn1 v5.4s, v30.4s, v19.4s
  add v31.8h, v5.8h, v29.8h
  trn1 v25.4s, v6.4s, v27.4s
  add v12.8h, v25.8h, v8.8h
  ldr q3, [x6]
  sub v30.8h, v5.8h, v29.8h
  sub v24.8h, v25.8h, v8.8h
  trn2 v6.2d, v12.2d, v24.2d
  ldr q18, [x6, #16]
  sqrdmulh v19.8h, v6.8h, v18.8h
  mul v9.8h, v6.8h, v3.8h
  trn2 v13.2d, v31.2d, v30.2d
  trn1 v5.2d, v31.2d, v30.2d
  ldr q27, [x6, #48]
  ldr q28, [x6, #112]
  trn1 v25.2d, v12.2d, v24.2d
  mls v9.8h, v19.8h, v0.h[0]
  sqrdmulh v21.8h, v13.8h, v18.8h
  add v23.8h, v25.8h, v9.8h
  sub v24.8h, v25.8h, v9.8h
  uzp2 v16.4s, v23.4s, v24.4s
  uzp1 v14.4s, v23.4s, v24.4s
  ldr q25, [x6, #32]
  mul v1.8h, v13.8h, v3.8h
  mls v1.8h, v21.8h, v0.h[0]
  sub v23.8h, v5.8h, v1.8h
  add v29.8h, v5.8h, v1.8h
  uzp1 v17.4s, v29.4s, v23.4s
  sqrdmulh v22.8h, v16.8h, v27.8h
  mul v6.8h, v16.8h, v25.8h
  mls v6.8h, v22.8h, v0.h[0]
  uzp2 v19.4s, v29.4s, v23.4s
  mul v26.8h, v19.8h, v25.8h
  sqrdmulh v8.8h, v19.8h, v27.8h
  mls v26.8h, v8.8h, v0.h[0]
  ldr q16, [x6, #80]
  add v3.8h, v14.8h, v6.8h
  sub v1.8h, v17.8h, v26.8h
  mul v24.8h, v3.8h, v10.8h
  sqrdmulh v22.8h, v3.8h, v16.8h
  sub v30.8h, v14.8h, v6.8h
  sqrdmulh v12.8h, v30.8h, v28.8h
  add v19.8h, v17.8h, v26.8h
  mls v24.8h, v22.8h, v0.h[0]
  sub v31.8h, v19.8h, v24.8h
  mul v4.8h, v30.8h, v15.8h
  add v29.8h, v19.8h, v24.8h
  mls v4.8h, v12.8h, v0.h[0]
  sub v5.8h, v1.8h, v4.8h
  stp q31, q5, [x0, #32]
  add v9.8h, v1.8h, v4.8h
  stp q29, q9, [x0]
  ldp d8, d9, [sp, #0]
  ldp d10, d11, [sp, #16]
  ldp d12, d13, [sp, #32]
  ldp d14, d15, [sp, #48]
  add sp, sp, #64
  .cfi_def_cfa 31, 0
  .cfi_restore 72
  .cfi_restore 73
  .cfi_restore 74
  .cfi_restore 75
  .cfi_restore 76
  .cfi_restore 77
  .cfi_restore 78
  .cfi_restore 79
  ret
FASTP_END fastpq_kem_row3_neon

FASTP_TEXT fastpq_kem_row4_neon
/* A row of 4 products and four layers of the inverse NTT, times 2^-16. For 0 <= a < 4096 and factors with |x| <= 17600, the results satisfy |x| <= 7778. */
  .p2align 6
FASTP_LOCAL fastpq_kem_row4_neon
  sub sp, sp, #64
  .cfi_def_cfa 31, 64
  stp d8, d9, [sp, #0]
  stp d10, d11, [sp, #16]
  stp d12, d13, [sp, #32]
  stp d14, d15, [sp, #48]
  .cfi_offset 72, -64
  .cfi_offset 73, -56
  .cfi_offset 74, -48
  .cfi_offset 75, -40
  .cfi_offset 76, -32
  .cfi_offset 77, -24
  .cfi_offset 78, -16
  .cfi_offset 79, -8
  add x3, x1, #576
  ldp q3, q29, [x3, #608]
  ldp q24, q10, [x3, #-576]
  uzp1 v12.8h, v3.8h, v29.8h
  add x4, x2, #1024
  ldp q23, q25, [x4, #-1024]
  uzp2 v7.8h, v24.8h, v10.8h
  ldp q31, q0, [x3]
  ldp q18, q17, [x4, #-960]
  ldp q4, q9, [x3, #576]
  uzp1 v24.8h, v24.8h, v10.8h
  smull v14.4s, v24.4h, v25.4h
  smull2 v22.4s, v24.8h, v25.8h
  smlal2 v22.4s, v7.8h, v23.8h
  ldp q15, q28, [x3, #-544]
  uzp2 v25.8h, v31.8h, v0.8h
  uzp1 v13.8h, v15.8h, v28.8h
  ldp q20, q10, [x4, #-992]
  smull v16.4s, v13.4h, v20.4h
  ldp q19, q11, [x3, #32]
  uzp2 v6.8h, v15.8h, v28.8h
  uzp2 v26.8h, v4.8h, v9.8h
  smull2 v5.4s, v24.8h, v23.8h
  smlal v14.4s, v7.4h, v23.4h
  smull v30.4s, v24.4h, v23.4h
  smlal v30.4s, v7.4h, v18.4h
  smull2 v8.4s, v13.8h, v20.8h
  smlal2 v8.4s, v6.8h, v17.8h
  add x8, x3, #1728
  uzp2 v27.8h, v3.8h, v29.8h
  uzp1 v1.8h, v19.8h, v11.8h
  smull v3.4s, v13.4h, v10.4h
  smlal2 v5.4s, v7.8h, v18.8h
  FASTP_ADR x6, Lkem_neon_row4_factors
  uzp1 v21.8h, v31.8h, v0.8h
  uzp2 v2.8h, v19.8h, v11.8h
  ldp q18, q11, [x8, #-544]
  mov x9, #7
  smlal v16.4s, v6.4h, v17.4h
  uzp1 v31.8h, v4.8h, v9.8h
  smull2 v4.4s, v13.8h, v10.8h
  ldp q13, q15, [x8, #-576]
  add x7, x4, #2048
  ldp q23, q24, [x4]
  uzp1 v10.8h, v13.8h, v15.8h
  smlal v3.4s, v6.4h, v20.4h
  smlal v30.4s, v21.4h, v23.4h
  uzp2 v17.8h, v18.8h, v11.8h
  smlal2 v4.4s, v6.8h, v20.8h
  uzp1 v18.8h, v18.8h, v11.8h
  ldp q29, q7, [x4, #64]
  ldp q11, q19, [x4, #32]
  smlal v14.4s, v21.4h, v24.4h
  uzp2 v13.8h, v13.8h, v15.8h
  smlal v14.4s, v25.4h, v23.4h
  smlal v30.4s, v25.4h, v29.4h
  FASTP_ADR x15, Lkem_neon_row4
  ldr q0, [x15]
  smlal v16.4s, v1.4h, v11.4h
  ldp q20, q15, [x7, #-1024]
  smlal2 v22.4s, v21.8h, v24.8h
  smlal v3.4s, v1.4h, v19.4h
  smlal2 v22.4s, v25.8h, v23.8h
  smlal2 v8.4s, v1.8h, v11.8h
  smlal v16.4s, v2.4h, v7.4h
  smlal2 v22.4s, v31.8h, v15.8h
  smlal v14.4s, v31.4h, v15.4h
  smlal v14.4s, v26.4h, v20.4h
  smlal2 v5.4s, v21.8h, v23.8h
  ldp q6, q9, [x7, #-992]
  smlal2 v4.4s, v1.8h, v19.8h
  smlal v16.4s, v12.4h, v6.4h
  smlal v3.4s, v2.4h, v11.4h
  smlal2 v5.4s, v25.8h, v29.8h
  ldp q25, q19, [x7, #64]
  smlal2 v5.4s, v31.8h, v20.8h
  ldp q24, q29, [x7, #-960]
  smlal v16.4s, v27.4h, v29.4h
  smlal v30.4s, v31.4h, v20.4h
  smlal2 v5.4s, v26.8h, v24.8h
  smlal v30.4s, v26.4h, v24.4h
  smlal v3.4s, v12.4h, v9.4h
  smlal v3.4s, v27.4h, v6.4h
  smlal2 v8.4s, v2.8h, v7.8h
  smlal2 v8.4s, v12.8h, v6.8h
  smlal2 v8.4s, v27.8h, v29.8h
  ldp q21, q7, [x7]
  smlal v14.4s, v10.4h, v7.4h
  ldp q28, q29, [x7, #32]
  smlal v16.4s, v18.4h, v28.4h
  smlal2 v4.4s, v2.8h, v11.8h
  smlal v3.4s, v18.4h, v29.4h
  smlal2 v4.4s, v12.8h, v9.8h
  smlal2 v4.4s, v27.8h, v6.8h
  smlal2 v4.4s, v18.8h, v29.8h
  smlal v14.4s, v13.4h, v21.4h
  smlal2 v22.4s, v26.8h, v20.8h
  smlal v30.4s, v10.4h, v21.4h
  smlal v30.4s, v13.4h, v25.4h
  smlal2 v4.4s, v17.8h, v28.8h
  smlal2 v8.4s, v18.8h, v28.8h
  smlal2 v5.4s, v10.8h, v21.8h
  smlal2 v8.4s, v17.8h, v19.8h
  smlal v16.4s, v17.4h, v19.4h
  uzp1 v9.8h, v30.8h, v14.8h
  smlal v3.4s, v17.4h, v28.4h
  uzp1 v19.8h, v16.8h, v3.8h
  mul v1.8h, v19.8h, v0.h[1]
  smlal2 v3.4s, v1.8h, v0.h[0]
  smlal2 v5.4s, v13.8h, v25.8h
  smlal v16.4s, v1.4h, v0.h[0]
  trn2 v19.8h, v16.8h, v3.8h
  smlal2 v22.4s, v10.8h, v7.8h
  smlal2 v22.4s, v13.8h, v21.8h
  uzp1 v23.8h, v5.8h, v22.8h
  mul v12.8h, v23.8h, v0.h[1]
  uzp1 v17.8h, v8.8h, v4.8h
  mul v27.8h, v17.8h, v0.h[1]
  smlal2 v4.4s, v27.8h, v0.h[0]
  smlal v8.4s, v27.4h, v0.h[0]
  mul v11.8h, v9.8h, v0.h[1]
  smlal v30.4s, v11.4h, v0.h[0]
  smlal2 v14.4s, v11.8h, v0.h[0]
  smlal2 v22.4s, v12.8h, v0.h[0]
  trn2 v7.8h, v8.8h, v4.8h
  trn2 v25.8h, v30.8h, v14.8h
  smlal v5.4s, v12.4h, v0.h[0]
  trn2 v2.8h, v5.8h, v22.8h
  .p2align 4
Lfastpq_kem_row4_neon_loop:
  ldp q28, q22, [x3, #-480]
  ldp q8, q11, [x3, #-512]
  ldp q9, q30, [x4, #-864]
  uzp1 v10.8h, v28.8h, v22.8h
  uzp1 v21.8h, v8.8h, v11.8h
  ldp q31, q13, [x4, #-896]
  smull2 v26.4s, v10.8h, v13.8h
  ldp q17, q20, [x3, #96]
  smull v12.4s, v10.4h, v31.4h
  ldr q18, [x6, #16]
  uzp2 v23.8h, v28.8h, v22.8h
  ldp q6, q27, [x4, #-928]
  trn2 v4.4s, v19.4s, v7.4s
  smlal2 v26.4s, v23.8h, v31.8h
  smull v29.4s, v10.4h, v13.4h
  trn2 v22.4s, v25.4s, v2.4s
  trn1 v25.4s, v25.4s, v2.4s
  smull2 v13.4s, v10.8h, v31.8h
  smull2 v1.4s, v21.8h, v27.8h
  trn1 v14.4s, v19.4s, v7.4s
  sub v2.8h, v14.8h, v4.8h
  smull v16.4s, v21.4h, v27.4h
  smull v7.4s, v21.4h, v6.4h
  smull2 v19.4s, v21.8h, v6.8h
  smlal v29.4s, v23.4h, v31.4h
  uzp2 v24.8h, v8.8h, v11.8h
  smlal2 v1.4s, v24.8h, v6.8h
  smlal v16.4s, v24.4h, v6.4h
  uzp1 v31.8h, v17.8h, v20.8h
  ldp q5, q3, [x4, #128]
  smlal v29.4s, v31.4h, v3.4h
  add v28.8h, v14.8h, v4.8h
  trn2 v21.2d, v28.2d, v2.2d
  smlal v7.4s, v24.4h, v9.4h
  smlal2 v26.4s, v31.8h, v3.8h
  smlal2 v19.4s, v24.8h, v9.8h
  trn1 v28.2d, v28.2d, v2.2d
  ldr q8, [x6]
  sqrdmulh v10.8h, v21.8h, v18.8h
  ldp q14, q6, [x3, #64]
  uzp1 v3.8h, v14.8h, v6.8h
  ldp q4, q27, [x4, #96]
  smlal2 v13.4s, v23.8h, v30.8h
  uzp2 v20.8h, v17.8h, v20.8h
  uzp2 v17.8h, v14.8h, v6.8h
  add v6.8h, v25.8h, v22.8h
  mul v15.8h, v21.8h, v8.8h
  smlal v7.4s, v3.4h, v4.4h
  sub v14.8h, v25.8h, v22.8h
  ldp q22, q25, [x4, #160]
  smlal v16.4s, v3.4h, v27.4h
  ldp q2, q11, [x3, #640]
  uzp1 v24.8h, v2.8h, v11.8h
  smlal2 v1.4s, v3.8h, v27.8h
  ldr q9, [x6, #32]
  uzp2 v27.8h, v2.8h, v11.8h
  smlal v12.4s, v23.4h, v30.4h
  trn2 v2.2d, v6.2d, v14.2d
  smlal v29.4s, v20.4h, v5.4h
  trn1 v14.2d, v6.2d, v14.2d
  sqrdmulh v23.8h, v14.8h, v0.h[3]
  smlal2 v13.4s, v31.8h, v5.8h
  mls v14.8h, v23.8h, v0.h[0]
  sqrdmulh v6.8h, v28.8h, v0.h[3]
  smlal2 v26.4s, v20.8h, v5.8h
  mul v21.8h, v2.8h, v8.8h
  smlal v16.4s, v17.4h, v4.4h
  smlal v7.4s, v17.4h, v22.4h
  smlal2 v19.4s, v3.8h, v4.8h
  smlal2 v1.4s, v17.8h, v4.8h
  ldp q4, q11, [x7, #-928]
  smlal v12.4s, v31.4h, v5.4h
  ldp q31, q23, [x3, #672]
  ldr q5, [x6, #80]
  mls v28.8h, v6.8h, v0.h[0]
  mls v15.8h, v10.8h, v0.h[0]
  uzp2 v3.8h, v31.8h, v23.8h
  sub v6.8h, v28.8h, v15.8h
  smlal2 v19.4s, v17.8h, v22.8h
  ldp q10, q22, [x8, #-512]
  add v30.8h, v28.8h, v15.8h
  sqrdmulh v18.8h, v2.8h, v18.8h
  smlal2 v13.4s, v20.8h, v25.8h
  uzp2 v17.4s, v30.4s, v6.4s
  mls v21.8h, v18.8h, v0.h[0]
  uzp1 v18.8h, v31.8h, v23.8h
  add v2.8h, v14.8h, v21.8h
  smlal v16.4s, v24.4h, v11.4h
  smlal v12.4s, v20.4h, v25.4h
  ldp q8, q20, [x7, #-896]
  smlal v29.4s, v18.4h, v20.4h
  smlal v12.4s, v18.4h, v8.4h
  add x4, x4, #96
  smlal v7.4s, v24.4h, v4.4h
  uzp1 v15.8h, v10.8h, v22.8h
  smlal2 v1.4s, v24.8h, v11.8h
  uzp1 v6.4s, v30.4s, v6.4s
  smlal v16.4s, v27.4h, v4.4h
  ldr q11, [x6, #48]
  ldp q28, q23, [x7, #-864]
  smlal v12.4s, v3.4h, v23.4h
  smlal2 v13.4s, v18.8h, v8.8h
  smlal2 v26.4s, v18.8h, v20.8h
  sqrdmulh v31.8h, v17.8h, v11.8h
  smlal2 v26.4s, v3.8h, v8.8h
  mul v17.8h, v17.8h, v9.8h
  uzp2 v22.8h, v10.8h, v22.8h
  ldp q10, q30, [x8, #-480]
  sub v20.8h, v14.8h, v21.8h
  smlal2 v1.4s, v27.8h, v4.8h
  mls v17.8h, v31.8h, v0.h[0]
  add v31.8h, v6.8h, v17.8h
  ldp q14, q25, [x7, #96]
  smlal2 v13.4s, v3.8h, v23.8h
  smlal v29.4s, v3.4h, v8.4h
  sub v17.8h, v6.8h, v17.8h
  uzp1 v21.8h, v10.8h, v30.8h
  smlal2 v19.4s, v24.8h, v4.8h
  smlal v7.4s, v27.4h, v28.4h
  ldp q23, q4, [x7, #128]
  smlal v12.4s, v21.4h, v23.4h
  smlal v16.4s, v15.4h, v25.4h
  smlal2 v19.4s, v27.8h, v28.8h
  smlal v29.4s, v21.4h, v4.4h
  ldr q28, [x6, #112]
  uzp2 v10.8h, v10.8h, v30.8h
  ldp q18, q8, [x7, #160]
  smlal v12.4s, v10.4h, v8.4h
  smlal v29.4s, v10.4h, v23.4h
  ldr q30, [x6, #64]
  smlal2 v19.4s, v15.8h, v14.8h
  smlal v7.4s, v15.4h, v14.4h
  smlal v7.4s, v22.4h, v18.4h
  smlal v16.4s, v22.4h, v14.4h
  smlal2 v26.4s, v21.8h, v4.8h
  uzp2 v4.4s, v2.4s, v20.4s
  uzp1 v27.8h, v7.8h, v16.8h
  sqrdmulh v24.8h, v4.8h, v11.8h
  smlal2 v13.4s, v21.8h, v23.8h
  smlal2 v13.4s, v10.8h, v8.8h
  smlal2 v26.4s, v10.8h, v23.8h
  mul v27.8h, v27.8h, v0.h[1]
  smlal2 v1.4s, v15.8h, v25.8h
  mul v6.8h, v4.8h, v9.8h
  smlal2 v1.4s, v22.8h, v14.8h
  smlal2 v19.4s, v22.8h, v18.8h
  mul v11.8h, v31.8h, v30.8h
  mls v6.8h, v24.8h, v0.h[0]
  uzp1 v25.4s, v2.4s, v20.4s
  add x7, x7, #96
  sub v23.8h, v25.8h, v6.8h
  sqrdmulh v9.8h, v17.8h, v28.8h
  uzp1 v10.8h, v13.8h, v26.8h
  sqrdmulh v22.8h, v31.8h, v5.8h
  add v20.8h, v25.8h, v6.8h
  smlal2 v16.4s, v27.8h, v0.h[0]
  mls v11.8h, v22.8h, v0.h[0]
  add v22.8h, v20.8h, v11.8h
  uzp1 v4.8h, v19.8h, v1.8h
  add x3, x3, #64
  mul v24.8h, v4.8h, v0.h[1]
  smlal2 v1.4s, v24.8h, v0.h[0]
  add x8, x8, #64
  ldr q2, [x6, #96]
  mul v3.8h, v17.8h, v2.8h
  uzp1 v5.8h, v12.8h, v29.8h
  smlal v19.4s, v24.4h, v0.h[0]
  trn2 v2.8h, v19.8h, v1.8h
  smlal v7.4s, v27.4h, v0.h[0]
  trn2 v25.8h, v7.8h, v16.8h
  mul v28.8h, v5.8h, v0.h[1]
  sub v31.8h, v20.8h, v11.8h
  mls v3.8h, v9.8h, v0.h[0]
  sub v16.8h, v23.8h, v3.8h
  mul v14.8h, v10.8h, v0.h[1]
  add v5.8h, v23.8h, v3.8h
  smlal v13.4s, v14.4h, v0.h[0]
  stp q22, q5, [x0]
  smlal2 v26.4s, v14.8h, v0.h[0]
  stp q31, q16, [x0, #32]
  add x0, x0, #64
  smlal2 v29.4s, v28.8h, v0.h[0]
  smlal v12.4s, v28.4h, v0.h[0]
  trn2 v19.8h, v12.8h, v29.8h
  trn2 v7.8h, v13.8h, v26.8h
  subs x9, x9, #1
  b.ne Lfastpq_kem_row4_neon_loop
  ldr q23, [x6, #80]
  trn2 v24.4s, v25.4s, v2.4s
  trn2 v4.4s, v19.4s, v7.4s
  trn1 v8.4s, v19.4s, v7.4s
  sub v18.8h, v8.8h, v4.8h
  add v26.8h, v8.8h, v4.8h
  trn2 v11.2d, v26.2d, v18.2d
  ldr q29, [x6, #32]
  ldr q31, [x6]
  trn1 v21.2d, v26.2d, v18.2d
  trn1 v18.4s, v25.4s, v2.4s
  add v6.8h, v18.8h, v24.8h
  sqrdmulh v9.8h, v21.8h, v0.h[3]
  ldr q5, [x6, #16]
  sqrdmulh v30.8h, v11.8h, v5.8h
  ldr q19, [x6, #96]
  mul v25.8h, v11.8h, v31.8h
  mls v25.8h, v30.8h, v0.h[0]
  sub v3.8h, v18.8h, v24.8h
  mls v21.8h, v9.8h, v0.h[0]
  ldr q11, [x6, #64]
  trn1 v17.2d, v6.2d, v3.2d
  sqrdmulh v7.8h, v17.8h, v0.h[3]
  mls v17.8h, v7.8h, v0.h[0]
  trn2 v4.2d, v6.2d, v3.2d
  sqrdmulh v16.8h, v4.8h, v5.8h
  mul v1.8h, v4.8h, v31.8h
  mls v1.8h, v16.8h, v0.h[0]
  add v6.8h, v17.8h, v1.8h
  sub v7.8h, v17.8h, v1.8h
  ldr q27, [x6, #48]
  uzp2 v1.4s, v6.4s, v7.4s
  sub v10.8h, v21.8h, v25.8h
  add v12.8h, v21.8h, v25.8h
  sqrdmulh v26.8h, v1.8h, v27.8h
  uzp2 v4.4s, v12.4s, v10.4s
  sqrdmulh v18.8h, v4.8h, v27.8h
  uzp1 v20.4s, v12.4s, v10.4s
  mul v4.8h, v4.8h, v29.8h
  mul v17.8h, v1.8h, v29.8h
  ldr q28, [x6, #112]
  mls v4.8h, v18.8h, v0.h[0]
  uzp1 v8.4s, v6.4s, v7.4s
  add v14.8h, v20.8h, v4.8h
  sqrdmulh v31.8h, v14.8h, v23.8h
  mls v17.8h, v26.8h, v0.h[0]
  sub v16.8h, v20.8h, v4.8h
  sub v10.8h, v8.8h, v17.8h
  mul v7.8h, v14.8h, v11.8h
  mls v7.8h, v31.8h, v0.h[0]
  add v27.8h, v8.8h, v17.8h
  add v23.8h, v27.8h, v7.8h
  sqrdmulh v31.8h, v16.8h, v28.8h
  mul v12.8h, v16.8h, v19.8h
  mls v12.8h, v31.8h, v0.h[0]
  sub v6.8h, v10.8h, v12.8h
  sub v24.8h, v27.8h, v7.8h
  stp q24, q6, [x0, #32]
  add v10.8h, v10.8h, v12.8h
  stp q23, q10, [x0]
  ldp d8, d9, [sp, #0]
  ldp d10, d11, [sp, #16]
  ldp d12, d13, [sp, #32]
  ldp d14, d15, [sp, #48]
  add sp, sp, #64
  .cfi_def_cfa 31, 0
  .cfi_restore 72
  .cfi_restore 73
  .cfi_restore 74
  .cfi_restore 75
  .cfi_restore 76
  .cfi_restore 77
  .cfi_restore 78
  .cfi_restore 79
  ret
FASTP_END fastpq_kem_row4_neon

FASTP_TEXT fastpq_kem_middle_neon
/* The last three layers of the inverse NTT, in place. From halfwords with |x| <= 23594 to halfwords with |x| <= 32438. */
  .p2align 6
FASTP_LOCAL fastpq_kem_middle_neon
  sub sp, sp, #48
  .cfi_def_cfa 31, 48
  stp d8, d9, [sp, #0]
  stp d10, d11, [sp, #16]
  stp d12, d13, [sp, #32]
  .cfi_offset 72, -48
  .cfi_offset 73, -40
  .cfi_offset 74, -32
  .cfi_offset 75, -24
  .cfi_offset 76, -16
  .cfi_offset 77, -8
  FASTP_ADR x1, Lkem_neon_middle_factors
  ldr q20, [x0, #64]
  ldr q0, [x0, #448]
  ldr q18, [x1, #16]
  sqrdmulh v7.8h, v0.8h, v18.8h
  FASTP_ADR x11, Lkem_neon_middle
  ldr q4, [x1]
  ldr q5, [x11]
  ldr q23, [x0, #192]
  ldr q9, [x0]
  mul v13.8h, v0.8h, v4.8h
  mls v13.8h, v7.8h, v5.h[0]
  mul v7.8h, v23.8h, v4.8h
  ldr q17, [x0, #384]
  sqrdmulh v1.8h, v23.8h, v18.8h
  add v8.8h, v17.8h, v13.8h
  sqrdmulh v22.8h, v20.8h, v18.8h
  ldr q0, [x1, #32]
  sub v13.8h, v17.8h, v13.8h
  ldr q27, [x1, #64]
  mul v26.8h, v20.8h, v4.8h
  mls v26.8h, v22.8h, v5.h[0]
  ldr q3, [x1, #80]
  sub v17.8h, v9.8h, v26.8h
  add v20.8h, v9.8h, v26.8h
  mls v7.8h, v1.8h, v5.h[0]
  ldr q12, [x0, #128]
  sub v26.8h, v12.8h, v7.8h
  ldr q6, [x0, #320]
  mul v24.8h, v13.8h, v27.8h
  sqrdmulh v23.8h, v6.8h, v18.8h
  mul v25.8h, v6.8h, v4.8h
  mls v25.8h, v23.8h, v5.h[0]
  ldr q21, [x1, #48]
  mul v23.8h, v26.8h, v27.8h
  mov x3, #3
  add v30.8h, v12.8h, v7.8h
  sqrdmulh v1.8h, v30.8h, v21.8h
  sqrdmulh v27.8h, v8.8h, v21.8h
  ldr q10, [x0, #256]
  add v16.8h, v10.8h, v25.8h
  mul v19.8h, v8.8h, v0.8h
  sub v6.8h, v10.8h, v25.8h
  mls v19.8h, v27.8h, v5.h[0]
  sqrdmulh v22.8h, v13.8h, v3.8h
  mls v24.8h, v22.8h, v5.h[0]
  mul v18.8h, v30.8h, v0.8h
  mls v18.8h, v1.8h, v5.h[0]
  sqrdmulh v22.8h, v26.8h, v3.8h
  .p2align 4
Lfastpq_kem_middle_neon_loop:
  ldr q0, [x0, #80]
  ldr q31, [x0, #464]
  sub v25.8h, v16.8h, v19.8h
  ldr q7, [x1, #240]
  sqrdmulh v29.8h, v31.8h, v7.8h
  ldr q3, [x1, #224]
  mul v13.8h, v31.8h, v3.8h
  ldr q8, [x1, #208]
  sqrdmulh v10.8h, v0.8h, v7.8h
  ldr q9, [x1, #128]
  mls v13.8h, v29.8h, v5.h[0]
  ldr q12, [x0, #208]
  sqrdmulh v1.8h, v12.8h, v7.8h
  mul v28.8h, v0.8h, v3.8h
  ldr q11, [x1, #144]
  mul v27.8h, v12.8h, v3.8h
  mls v23.8h, v22.8h, v5.h[0]
  add v31.8h, v17.8h, v23.8h
  ldr q12, [x1, #192]
  add v21.8h, v16.8h, v19.8h
  ldr q26, [x0, #336]
  mul v19.8h, v26.8h, v3.8h
  sub v2.8h, v6.8h, v24.8h
  ldr q29, [x1, #112]
  ldr q30, [x0, #272]
  add v16.8h, v6.8h, v24.8h
  mul v22.8h, v16.8h, v9.8h
  mls v27.8h, v1.8h, v5.h[0]
  ldr q1, [x1, #176]
  ldr q6, [x1, #96]
  sqrdmulh v0.8h, v16.8h, v11.8h
  sqrdmulh v11.8h, v2.8h, v8.8h
  ldr q4, [x0, #400]
  sub v9.8h, v4.8h, v13.8h
  sqrdmulh v16.8h, v26.8h, v7.8h
  add v3.8h, v4.8h, v13.8h
  sub v8.8h, v20.8h, v18.8h
  mul v26.8h, v2.8h, v12.8h
  ldr q12, [x1, #288]
  ldr q13, [x0, #144]
  add v24.8h, v20.8h, v18.8h
  mls v19.8h, v16.8h, v5.h[0]
  add v16.8h, v30.8h, v19.8h
  ldr q7, [x1, #256]
  mls v26.8h, v11.8h, v5.h[0]
  sqrdmulh v11.8h, v21.8h, v29.8h
  ldr q18, [x1, #272]
  ldr q20, [x1, #160]
  sub v17.8h, v17.8h, v23.8h
  add v29.8h, v13.8h, v27.8h
  ldr q4, [x1, #304]
  sqrdmulh v2.8h, v25.8h, v1.8h
  mul v21.8h, v21.8h, v6.8h
  mls v28.8h, v10.8h, v5.h[0]
  sqrdmulh v10.8h, v9.8h, v4.8h
  sub v1.8h, v13.8h, v27.8h
  ldr q13, [x0, #16]
  sub v6.8h, v30.8h, v19.8h
  mul v25.8h, v25.8h, v20.8h
  mls v21.8h, v11.8h, v5.h[0]
  sub v27.8h, v24.8h, v21.8h
  add v20.8h, v13.8h, v28.8h
  mls v25.8h, v2.8h, v5.h[0]
  add v11.8h, v24.8h, v21.8h
  sub v21.8h, v8.8h, v25.8h
  sqrdmulh v23.8h, v3.8h, v18.8h
  mls v22.8h, v0.8h, v5.h[0]
  mul v19.8h, v3.8h, v7.8h
  add v2.8h, v31.8h, v22.8h
  str q27, [x0, #256]
  mul v24.8h, v9.8h, v12.8h
  add v3.8h, v8.8h, v25.8h
  mls v19.8h, v23.8h, v5.h[0]
  add x1, x1, #224
  str q3, [x0, #128]
  sub v30.8h, v17.8h, v26.8h
  str q21, [x0, #384]
  mul v23.8h, v1.8h, v12.8h
  sqrdmulh v27.8h, v29.8h, v18.8h
  add v8.8h, v17.8h, v26.8h
  mls v24.8h, v10.8h, v5.h[0]
  sub v17.8h, v13.8h, v28.8h
  mul v18.8h, v29.8h, v7.8h
  sub v3.8h, v31.8h, v22.8h
  str q11, [x0]
  sqrdmulh v22.8h, v1.8h, v4.8h
  str q3, [x0, #320]
  str q30, [x0, #448]
  str q2, [x0, #64]
  str q8, [x0, #192]
  add x0, x0, #16
  mls v18.8h, v27.8h, v5.h[0]
  subs x3, x3, #1
  b.ne Lfastpq_kem_middle_neon_loop
  ldr q13, [x1, #208]
  add v10.8h, v6.8h, v24.8h
  ldr q1, [x1, #176]
  ldr q8, [x1, #144]
  ldr q28, [x1, #112]
  sqrdmulh v4.8h, v10.8h, v8.8h
  sub v11.8h, v6.8h, v24.8h
  sub v2.8h, v20.8h, v18.8h
  ldr q25, [x1, #96]
  ldr q7, [x1, #192]
  add v21.8h, v16.8h, v19.8h
  mul v27.8h, v21.8h, v25.8h
  ldr q12, [x1, #160]
  sqrdmulh v29.8h, v11.8h, v13.8h
  mls v23.8h, v22.8h, v5.h[0]
  sqrdmulh v8.8h, v21.8h, v28.8h
  sub v25.8h, v17.8h, v23.8h
  sub v13.8h, v16.8h, v19.8h
  sqrdmulh v16.8h, v13.8h, v1.8h
  mul v26.8h, v13.8h, v12.8h
  mls v26.8h, v16.8h, v5.h[0]
  sub v1.8h, v2.8h, v26.8h
  mul v11.8h, v11.8h, v7.8h
  add v6.8h, v17.8h, v23.8h
  ldr q9, [x1, #128]
  mul v7.8h, v10.8h, v9.8h
  add v31.8h, v2.8h, v26.8h
  str q31, [x0, #128]
  mls v7.8h, v4.8h, v5.h[0]
  str q1, [x0, #384]
  mls v11.8h, v29.8h, v5.h[0]
  sub v10.8h, v25.8h, v11.8h
  add v9.8h, v6.8h, v7.8h
  str q9, [x0, #64]
  add v21.8h, v20.8h, v18.8h
  mls v27.8h, v8.8h, v5.h[0]
  sub v20.8h, v21.8h, v27.8h
  sub v7.8h, v6.8h, v7.8h
  str q20, [x0, #256]
  add v8.8h, v21.8h, v27.8h
  add v19.8h, v25.8h, v11.8h
  str q19, [x0, #192]
  str q10, [x0, #448]
  str q8, [x0]
  str q7, [x0, #320]
  ldp d8, d9, [sp, #0]
  ldp d10, d11, [sp, #16]
  ldp d12, d13, [sp, #32]
  add sp, sp, #48
  .cfi_def_cfa 31, 0
  .cfi_restore 72
  .cfi_restore 73
  .cfi_restore 74
  .cfi_restore 75
  .cfi_restore 76
  .cfi_restore 77
  ret
FASTP_END fastpq_kem_middle_neon

FASTP_TEXT fastpq_kem_row2_with_neon
/* A row of 2 products and four layers of the inverse NTT, times 2^-16. Interleaved with it, the block at x4 is added to the state at x3 + 208, and 16 rounds follow. For 0 <= a < 4096 and factors with |x| <= 17600, the results satisfy |x| <= 18704. */
  .p2align 6
FASTP_LOCAL fastpq_kem_row2_with_neon
  sub sp, sp, #96
  .cfi_def_cfa 31, 96
  stp x19, x20, [sp, #0]
  stp x21, x22, [sp, #16]
  stp x23, x24, [sp, #32]
  stp x25, x26, [sp, #48]
  stp x27, x28, [sp, #64]
  stp x29, x30, [sp, #80]
  .cfi_offset 19, -96
  .cfi_offset 20, -88
  .cfi_offset 21, -80
  .cfi_offset 22, -72
  .cfi_offset 23, -64
  .cfi_offset 24, -56
  .cfi_offset 25, -48
  .cfi_offset 26, -40
  .cfi_offset 27, -32
  .cfi_offset 28, -24
  .cfi_offset 29, -16
  .cfi_offset 30, -8
  ldr x29, [x3, #272]
  ldr x27, [x3, #256]
  ldr x10, [x3, #248]
  ldr x20, [x4, #8]
  ldr x30, [x4, #16]
  FASTP_ADR x22, Lkem_neon_row2_with
  ldr x28, [x3, #224]
  ldr x5, [x3, #208]
  ldr x6, [x4]
  eor x25, x5, x6
  mov x15, x25
  eor x21, x28, x30
  ldr x7, [x3, #216]
  eor x26, x7, x20
  ldr x6, [x4, #32]
  ror x28, x21, #14
  ldr x24, [x4, #40]
  FASTP_ADR x9, Lkem_neon_rounds
  eor x23, x10, x24
  ror x11, x23, #3
  ldr x8, [x4, #104]
  str x25, [x3, #208]
  ldr x14, [x3, #232]
  eor x15, x15, x23
  ldr x24, [x4, #56]
  ldr x7, [x4, #24]
  eor x7, x14, x7
  ldr x19, [x3, #240]
  eor x12, x19, x6
  ldr x5, [x3, #264]
  mov x14, x12
  ldr q0, [x22]
  add x10, x1, #576
  ldr x23, [x4, #48]
  str x28, [x3, #224]
  str x11, [x3, #248]
  ror x20, x12, #44
  str x20, [x3, #240]
  eor x11, x27, x23
  ldr x16, [x3, #280]
  str x7, [x3, #232]
  mov x13, x7
  mov x22, x21
  ldr x20, [x3, #312]
  mov x6, x26
  ldr x17, [x4, #72]
  ldr x30, [x4, #128]
  eor x16, x16, x17
  ror x25, x26, #21
  str x25, [x3, #216]
  ldr x23, [x4, #88]
  ldr x27, [x4, #112]
  ror x19, x16, #20
  ldr x25, [x3, #304]
  ldr x12, [x4, #64]
  eor x26, x29, x12
  eor x17, x13, x26
  eor x1, x5, x24
  ror x28, x11, #45
  ror x29, x1, #61
  eor x7, x14, x16
  ldr x24, [x4, #80]
  ldr x21, [x3, #288]
  eor x24, x21, x24
  ldr x5, [x3, #296]
  ror x12, x26, #28
  ldr x21, [x4, #96]
  eor x6, x6, x11
  eor x11, x20, x8
  eor x13, x17, x11
  ldr x26, [x4, #120]
  str x12, [x3, #272]
  ldr x12, [x3, #336]
  eor x17, x5, x23
  ldr x20, [x3, #360]
  eor x15, x15, x24
  ror x16, x11, #1
  ror x11, x17, #8
  str x29, [x3, #264]
  str x28, [x3, #256]
  str x11, [x3, #296]
  eor x28, x25, x21
  eor x4, x22, x1
  ldr x5, [x3, #320]
  eor x22, x4, x28
  eor x8, x5, x27
  ror x25, x28, #18
  str x25, [x3, #304]
  eor x23, x7, x8
  ldr x27, [x3, #328]
  ldr x7, [x3, #344]
  eor x5, x12, x30
  eor x29, x6, x17
  eor x1, x23, x20
  ldr x23, [x3, #400]
  eor x4, x22, x7
  ldr x17, [x3, #352]
  ror x21, x17, #27
  eor x6, x29, x5
  ldr x22, [x3, #376]
  ror x30, x5, #15
  ldr x29, [x3, #368]
  ror x25, x24, #25
  ldr x12, [x3, #392]
  ldr x28, [x3, #384]
  eor x26, x27, x26
  ror x11, x29, #39
  str x21, [x3, #352]
  ror x21, x8, #6
  ror x14, x22, #41
  str x14, [x3, #376]
  str x30, [x3, #336]
  str x25, [x3, #288]
  str x11, [x3, #368]
  ror x24, x23, #55
  eor x13, x13, x17
  eor x13, x13, x12
  ror x25, x26, #10
  str x25, [x3, #328]
  add x14, x2, #1024
  eor x15, x15, x26
  eor x2, x4, x28
  eor x6, x6, x22
  ror x8, x28, #2
  str x24, [x3, #400]
  str x8, [x3, #384]
  eor x15, x15, x29
  ror x29, x7, #56
  ror x22, x20, #36
  str x22, [x3, #360]
  str x19, [x3, #280]
  str x21, [x3, #320]
  ror x26, x12, #62
  str x29, [x3, #344]
  str x26, [x3, #392]
  eor x7, x1, x23
  str x16, [x3, #312]
  FASTP_ADR x5, Lkem_neon_row2_with_factors
  mov x1, #8
  .p2align 4
Lfastpq_kem_row2_with_neon_loop:
  eor x17, x7, x6, ror #63
  ldp q22, q16, [x10, #-544]
  ldp q23, q20, [x10, #32]
  ldr x8, [x3, #208]
  eor x16, x2, x7, ror #63
  ldp q27, q24, [x10, #-576]
  ldr x26, [x3, #352]
  eor x7, x16, x26, ror #37
  uzp1 v5.8h, v22.8h, v16.8h
  eor x4, x13, x15, ror #63
  ldr x24, [x3, #304]
  ldp q17, q18, [x14, #-992]
  ldr x12, [x3, #256]
  ldr x20, [x3, #400]
  eor x19, x17, x8
  eor x29, x4, x20, ror #9
  eor x11, x15, x2, ror #63
  eor x21, x11, x12, ror #19
  bic x23, x21, x19, ror #44
  smull v29.4s, v5.4h, v17.4h
  ldp q21, q25, [x14, #-1024]
  bic x20, x19, x29, ror #50
  ldp q31, q6, [x10]
  eor x25, x23, x29, ror #30
  bic x27, x29, x7, ror #57
  ldp q4, q3, [x14, #-960]
  eor x29, x20, x7, ror #43
  smull v2.4s, v5.4h, v18.4h
  eor x12, x6, x13, ror #63
  eor x2, x12, x24, ror #46
  uzp2 v16.8h, v22.8h, v16.8h
  ldr x23, [x3, #336]
  uzp1 v19.8h, v27.8h, v24.8h
  bic x13, x2, x21, ror #63
  smull v28.4s, v19.4h, v25.4h
  ldr x24, [x3, #232]
  ldr x28, [x3, #384]
  bic x26, x7, x2, ror #42
  smull2 v30.4s, v5.8h, v17.8h
  eor x8, x16, x24
  uzp2 v1.8h, v31.8h, v6.8h
  eor x30, x12, x28, ror #62
  ldr x22, [x9]
  smull2 v5.4s, v5.8h, v18.8h
  smull2 v7.4s, v19.8h, v25.8h
  eor x19, x19, x13, ror #21
  eor x13, x26, x21, ror #41
  eor x19, x19, x22
  mov x15, x19
  ldr x20, [x3, #288]
  uzp2 v24.8h, v27.8h, v24.8h
  eor x28, x11, x23, ror #49
  str x25, [x3, #32]
  smlal v28.4s, v24.4h, v21.4h
  eor x2, x27, x2, ror #35
  bic x21, x30, x28, ror #16
  ldr x22, [x3, #280]
  eor x24, x4, x22, ror #44
  stp x19, x13, [x3]
  uzp1 v25.8h, v23.8h, v20.8h
  ror x7, x25, #20
  ror x6, x13, #43
  uzp2 v26.8h, v23.8h, v20.8h
  bic x22, x8, x30, ror #31
  eor x23, x17, x20, ror #39
  bic x20, x28, x23, ror #42
  eor x21, x21, x23, ror #58
  eor x28, x22, x28, ror #47
  ldp q22, q27, [x14, #32]
  ldr x19, [x3, #360]
  eor x27, x4, x19, ror #28
  ror x19, x2, #50
  bic x13, x23, x24, ror #47
  eor x22, x13, x8, ror #39
  eor x15, x15, x22, ror #61
  smlal v29.4s, v16.4h, v3.4h
  smlal v2.4s, v16.4h, v17.4h
  ldr x26, [x3, #368]
  eor x23, x20, x24, ror #25
  smlal2 v5.4s, v16.8h, v17.8h
  eor x6, x6, x23, ror #19
  ldr x20, [x3, #264]
  eor x25, x12, x20, ror #3
  bic x8, x24, x8, ror #56
  eor x26, x17, x26, ror #25
  ldr x20, [x3, #312]
  stp x22, x23, [x3, #40]
  mov x23, x29
  stp x2, x29, [x3, #16]
  eor x29, x16, x20, ror #63
  smull v23.4s, v19.4h, v21.4h
  smlal v2.4s, v25.4h, v27.4h
  ldp q20, q17, [x14, #64]
  ldr x24, [x3, #216]
  eor x13, x23, x28, ror #36
  smlal2 v5.4s, v25.8h, v27.8h
  eor x20, x8, x30, ror #23
  bic x22, x29, x25, ror #19
  eor x30, x19, x21, ror #3
  eor x7, x7, x20, ror #44
  stp x21, x28, [x3, #56]
  smlal v29.4s, v25.4h, v22.4h
  smlal2 v30.4s, v16.8h, v3.8h
  ldp q18, q27, [x14]
  bic x21, x27, x29, ror #47
  eor x28, x11, x24, ror #43
  ldr x23, [x3, #344]
  uzp1 v31.8h, v31.8h, v6.8h
  bic x24, x26, x27, ror #10
  bic x19, x28, x26, ror #47
  str x20, [x3, #72]
  eor x27, x19, x27, ror #57
  eor x2, x22, x28, ror #24
  eor x15, x15, x2, ror #39
  bic x8, x25, x28, ror #5
  smlal2 v30.4s, v25.8h, v22.8h
  smlal v2.4s, v26.4h, v22.4h
  ldr x22, [x3, #240]
  smlal v23.4s, v24.4h, v4.4h
  eor x20, x24, x29, ror #57
  smull2 v3.4s, v19.8h, v21.8h
  stp x20, x27, [x3, #96]
  smlal v29.4s, v26.4h, v17.4h
  eor x29, x8, x26, ror #52
  ldr x8, [x3, #224]
  smlal2 v30.4s, v26.8h, v17.8h
  smlal2 v5.4s, v26.8h, v22.8h
  eor x28, x21, x25, ror #2
  ldr x21, [x3, #392]
  eor x13, x13, x27, ror #63
  smlal2 v3.4s, v24.8h, v4.8h
  smlal v28.4s, v31.4h, v27.4h
  eor x24, x12, x23, ror #8
  ldr x26, [x3, #296]
  stp x2, x28, [x3, #80]
  eor x30, x30, x20, ror #46
  ldr x19, [x3, #248]
  smlal2 v3.4s, v31.8h, v18.8h
  eor x2, x6, x28, ror #56
  eor x25, x11, x26, ror #56
  eor x19, x17, x19, ror #61
  bic x26, x25, x19, ror #38
  smlal v23.4s, v31.4h, v18.4h
  ldr x20, [x3, #320]
  str x29, [x3, #112]
  bic x27, x24, x25, ror #5
  eor x23, x27, x19, ror #43
  eor x21, x16, x21, ror #2
  uzp1 v25.8h, v30.8h, v5.8h
  eor x6, x4, x22, ror #20
  bic x22, x21, x24, ror #41
  bic x28, x6, x21, ror #35
  smlal2 v3.4s, v1.8h, v20.8h
  bic x19, x19, x6, ror #9
  eor x22, x22, x25, ror #46
  eor x30, x30, x22, ror #8
  eor x8, x12, x8, ror #50
  eor x28, x28, x24, ror #12
  smlal2 v7.4s, v24.8h, v21.8h
  eor x27, x19, x21, ror #44
  smlal v28.4s, v1.4h, v18.4h
  eor x12, x4, x20, ror #58
  mul v25.8h, v25.8h, v0.h[1]
  ldr x4, [x3, #272]
  eor x26, x26, x6, ror #47
  stp x26, x23, [x3, #120]
  smlal v23.4s, v1.4h, v20.4h
  uzp1 v19.8h, v29.8h, v2.8h
  ldr x24, [x3, #328]
  uzp1 v17.8h, v23.8h, v28.8h
  eor x16, x16, x4, ror #36
  bic x21, x12, x16, ror #48
  smlal2 v7.4s, v31.8h, v27.8h
  smlal2 v7.4s, v1.8h, v18.8h
  eor x7, x7, x29, ror #58
  eor x7, x7, x27, ror #28
  smlal v30.4s, v25.4h, v0.h[0]
  ldr x19, [x3]
  bic x6, x16, x8, ror #57
  mul v16.8h, v19.8h, v0.h[1]
  smlal2 v2.4s, v16.8h, v0.h[0]
  eor x20, x17, x24, ror #54
  bic x25, x20, x12, ror #2
  eor x24, x2, x23, ror #49
  mul v26.8h, v17.8h, v0.h[1]
  eor x4, x13, x28, ror #37
  eor x17, x25, x16, ror #50
  eor x23, x21, x8, ror #41
  ldr x16, [x3, #376]
  eor x11, x11, x16, ror #23
  stp x23, x17, [x3, #160]
  uzp1 v22.8h, v3.8h, v7.8h
  eor x24, x24, x17, ror #23
  stp x22, x28, [x3, #136]
  smlal2 v5.4s, v25.8h, v0.h[0]
  trn2 v19.8h, v30.8h, v5.8h
  bic x8, x8, x11, ror #60
  smlal v29.4s, v16.4h, v0.h[0]
  mul v25.8h, v22.8h, v0.h[1]
  bic x22, x11, x20, ror #25
  eor x6, x6, x11, ror #53
  str x6, [x3, #192]
  eor x12, x22, x12, ror #27
  eor x28, x30, x12, ror #62
  eor x13, x7, x6, ror #9
  eor x17, x13, x24, ror #63
  eor x15, x15, x26, ror #54
  eor x25, x15, x23, ror #25
  smlal v23.4s, v26.4h, v0.h[0]
  eor x20, x8, x20, ror #21
  ldr x23, [x9, #8]
  eor x16, x4, x20, ror #2
  eor x11, x16, x25, ror #63
  eor x8, x24, x16, ror #63
  trn2 v17.8h, v29.8h, v2.8h
  ldr x29, [x3, #96]
  eor x24, x8, x29, ror #46
  smlal v3.4s, v25.4h, v0.h[0]
  stp x12, x20, [x3, #176]
  smlal2 v7.4s, v25.8h, v0.h[0]
  trn2 v5.8h, v3.8h, v7.8h
  trn1 v4.4s, v17.4s, v19.4s
  eor x12, x28, x13, ror #63
  trn2 v18.4s, v17.4s, v19.4s
  add x10, x10, #64
  add v1.8h, v4.8h, v18.8h
  ldr x30, [x3, #24]
  ldr x15, [x3, #144]
  eor x6, x12, x15, ror #37
  ldr x26, [x3, #48]
  eor x4, x25, x28, ror #63
  eor x25, x17, x19
  sub v4.8h, v4.8h, v18.8h
  ldr q17, [x5, #16]
  eor x26, x4, x26, ror #19
  ldr x22, [x3, #192]
  ldr x21, [x3, #72]
  eor x29, x11, x21, ror #44
  eor x20, x11, x22, ror #9
  ldr x28, [x3, #80]
  bic x7, x24, x26, ror #63
  eor x15, x25, x7, ror #21
  ldr q7, [x5]
  str x27, [x3, #152]
  bic x22, x20, x6, ror #57
  eor x2, x22, x24, ror #35
  smlal2 v28.4s, v26.8h, v0.h[0]
  bic x13, x6, x24, ror #42
  eor x30, x12, x30
  eor x7, x13, x26, ror #41
  ror x13, x7, #43
  trn2 v19.2d, v1.2d, v4.2d
  trn2 v3.8h, v23.8h, v28.8h
  trn1 v26.4s, v3.4s, v5.4s
  trn2 v30.4s, v3.4s, v5.4s
  eor x28, x17, x28, ror #39
  ldr x24, [x3, #176]
  eor x27, x8, x24, ror #62
  bic x19, x30, x27, ror #31
  sub v29.8h, v26.8h, v30.8h
  trn1 v27.2d, v1.2d, v4.2d
  ldr x22, [x3, #128]
  eor x16, x4, x22, ror #49
  bic x24, x27, x16, ror #16
  sqrdmulh v21.8h, v19.8h, v17.8h
  bic x26, x26, x25, ror #44
  bic x25, x25, x20, ror #50
  eor x25, x25, x6, ror #43
  stp x2, x25, [x3, #224]
  eor x15, x15, x23
  ldr x23, [x3, #56]
  mul v22.8h, v19.8h, v7.8h
  bic x6, x16, x28, ror #42
  add v20.8h, v26.8h, v30.8h
  mov x22, x25
  eor x25, x24, x28, ror #58
  bic x24, x29, x30, ror #56
  eor x26, x26, x20, ror #30
  bic x20, x28, x29, ror #47
  eor x24, x24, x27, ror #23
  trn2 v30.2d, v20.2d, v29.2d
  eor x27, x6, x29, ror #25
  ldr x6, [x3, #8]
  eor x28, x19, x16, ror #47
  eor x16, x4, x6, ror #43
  eor x20, x20, x30, ror #39
  stp x15, x7, [x3, #208]
  ldr x29, [x3, #152]
  ror x7, x26, #20
  eor x6, x13, x27, ror #19
  stp x25, x28, [x3, #264]
  add x14, x14, #96
  eor x19, x22, x28, ror #36
  mls v22.8h, v21.8h, v0.h[0]
  add v28.8h, v27.8h, v22.8h
  ldr x28, [x3, #104]
  str x26, [x3, #240]
  ldr x13, [x3, #32]
  eor x26, x11, x29, ror #28
  eor x30, x8, x23, ror #3
  stp x20, x27, [x3, #248]
  ldr x23, [x3, #88]
  ldr x21, [x3, #160]
  sub v19.8h, v27.8h, v22.8h
  uzp2 v16.4s, v28.4s, v19.4s
  ror x2, x2, #50
  ldr q5, [x5, #48]
  eor x15, x15, x20, ror #61
  sqrdmulh v1.8h, v30.8h, v17.8h
  ldr x22, [x3, #136]
  eor x2, x2, x25, ror #3
  bic x25, x30, x16, ror #5
  eor x27, x12, x28, ror #63
  mul v27.8h, v30.8h, v7.8h
  mls v27.8h, v1.8h, v0.h[0]
  bic x28, x26, x27, ror #47
  uzp1 v4.4s, v28.4s, v19.4s
  eor x20, x28, x30, ror #2
  eor x6, x6, x20, ror #56
  bic x29, x27, x30, ror #19
  eor x29, x29, x16, ror #24
  ldr q3, [x5, #32]
  eor x15, x15, x29, ror #39
  trn1 v19.2d, v20.2d, v29.2d
  sqrdmulh v23.8h, v16.8h, v5.8h
  sub v24.8h, v19.8h, v27.8h
  str x24, [x3, #280]
  add v2.8h, v19.8h, v27.8h
  eor x21, x17, x21, ror #25
  ldr q20, [x5, #80]
  bic x30, x21, x26, ror #10
  eor x27, x30, x27, ror #57
  mul v27.8h, v16.8h, v3.8h
  eor x24, x7, x24, ror #44
  ldr x7, [x3, #40]
  bic x30, x16, x21, ror #47
  eor x25, x25, x21, ror #52
  eor x2, x2, x27, ror #46
  uzp2 v7.4s, v2.4s, v24.4s
  mul v17.8h, v7.8h, v3.8h
  uzp1 v1.4s, v2.4s, v24.4s
  mls v27.8h, v23.8h, v0.h[0]
  eor x26, x30, x26, ror #57
  eor x13, x11, x13, ror #20
  stp x27, x26, [x3, #304]
  ldr x30, [x3, #184]
  stp x29, x20, [x3, #288]
  eor x28, x4, x23, ror #56
  eor x16, x17, x7, ror #61
  add v23.8h, v4.8h, v27.8h
  ldr q19, [x5, #64]
  bic x21, x28, x16, ror #38
  bic x29, x16, x13, ror #9
  eor x21, x21, x13, ror #47
  sqrdmulh v24.8h, v7.8h, v5.8h
  ldr x27, [x3, #120]
  eor x15, x15, x21, ror #54
  eor x20, x8, x22, ror #8
  eor x22, x12, x30, ror #2
  bic x23, x13, x22, ror #35
  ldr x30, [x3, #112]
  mls v17.8h, v24.8h, v0.h[0]
  eor x7, x24, x25, ror #58
  sqrdmulh v30.8h, v23.8h, v20.8h
  bic x24, x20, x28, ror #5
  str x25, [x3, #320]
  ldr x25, [x3, #16]
  ldr q25, [x5, #96]
  eor x8, x8, x25, ror #50
  bic x13, x22, x20, ror #41
  eor x22, x29, x22, ror #44
  ldr x29, [x3, #168]
  eor x26, x19, x26, ror #63
  eor x19, x17, x27, ror #54
  sub v28.8h, v1.8h, v17.8h
  sub v24.8h, v4.8h, v27.8h
  eor x13, x13, x28, ror #46
  ldr q2, [x5, #112]
  eor x2, x2, x13, ror #8
  eor x20, x23, x20, ror #12
  ldr x25, [x3, #64]
  sqrdmulh v7.8h, v24.8h, v2.8h
  mul v31.8h, v23.8h, v19.8h
  str x22, [x3, #360]
  eor x23, x7, x22, ror #28
  stp x13, x20, [x3, #344]
  mls v31.8h, v30.8h, v0.h[0]
  eor x28, x26, x20, ror #37
  eor x13, x11, x30, ror #58
  eor x24, x24, x16, ror #43
  eor x16, x12, x25, ror #36
  eor x6, x6, x24, ror #49
  add v23.8h, v1.8h, v17.8h
  mul v4.8h, v24.8h, v25.8h
  add x9, x9, #16
  bic x30, x19, x13, ror #2
  eor x27, x30, x16, ror #50
  bic x20, x13, x16, ror #48
  eor x26, x20, x8, ror #41
  eor x29, x4, x29, ror #23
  stp x26, x27, [x3, #368]
  bic x25, x29, x19, ror #25
  bic x30, x8, x29, ror #60
  eor x30, x30, x19, ror #21
  eor x11, x25, x13, ror #27
  mls v4.8h, v7.8h, v0.h[0]
  eor x15, x15, x26, ror #25
  add v18.8h, v23.8h, v31.8h
  add v26.8h, v28.8h, v4.8h
  stp x11, x30, [x3, #384]
  eor x2, x2, x11, ror #62
  bic x20, x16, x8, ror #57
  eor x8, x20, x29, ror #53
  eor x7, x23, x8, ror #9
  str x8, [x3, #400]
  stp q18, q26, [x0]
  eor x6, x6, x27, ror #23
  eor x13, x28, x30, ror #2
  sub v29.8h, v23.8h, v31.8h
  stp x21, x24, [x3, #328]
  sub v22.8h, v28.8h, v4.8h
  stp q29, q22, [x0, #32]
  add x0, x0, #64
  subs x1, x1, #1
  b.ne Lfastpq_kem_row2_with_neon_loop
  ldp x19, x20, [sp, #0]
  ldp x21, x22, [sp, #16]
  ldp x23, x24, [sp, #32]
  ldp x25, x26, [sp, #48]
  ldp x27, x28, [sp, #64]
  ldp x29, x30, [sp, #80]
  add sp, sp, #96
  .cfi_def_cfa 31, 0
  .cfi_restore 19
  .cfi_restore 20
  .cfi_restore 21
  .cfi_restore 22
  .cfi_restore 23
  .cfi_restore 24
  .cfi_restore 25
  .cfi_restore 26
  .cfi_restore 27
  .cfi_restore 28
  .cfi_restore 29
  .cfi_restore 30
  ret
FASTP_END fastpq_kem_row2_with_neon

FASTP_TEXT fastpq_kem_row3_with_neon
/* A row of 3 products and four layers of the inverse NTT, times 2^-16. Interleaved with it, the block at x4 is added to the state at x3 + 208, and 16 rounds follow. For 0 <= a < 4096 and factors with |x| <= 17600, the results satisfy |x| <= 23594. */
  .p2align 6
FASTP_LOCAL fastpq_kem_row3_with_neon
  sub sp, sp, #112
  .cfi_def_cfa 31, 112
  stp x19, x20, [sp, #0]
  stp x21, x22, [sp, #16]
  stp x23, x24, [sp, #32]
  stp x25, x26, [sp, #48]
  stp x27, x28, [sp, #64]
  stp x29, x30, [sp, #80]
  stp d8, d9, [sp, #96]
  .cfi_offset 19, -112
  .cfi_offset 20, -104
  .cfi_offset 21, -96
  .cfi_offset 22, -88
  .cfi_offset 23, -80
  .cfi_offset 24, -72
  .cfi_offset 25, -64
  .cfi_offset 26, -56
  .cfi_offset 27, -48
  .cfi_offset 28, -40
  .cfi_offset 29, -32
  .cfi_offset 30, -24
  .cfi_offset 72, -16
  .cfi_offset 73, -8
  ldr x6, [x4]
  ldr x29, [x3, #216]
  ldr x25, [x4, #72]
  ldr x16, [x3, #248]
  add x14, x1, #576
  ldr x10, [x4, #8]
  ldr x5, [x4, #56]
  eor x30, x29, x10
  ldr x1, [x4, #24]
  ldr x19, [x3, #208]
  ldr x10, [x3, #312]
  eor x22, x19, x6
  FASTP_ADR x12, Lkem_neon_row3_with
  str x22, [x3, #208]
  ldr q0, [x12]
  add x8, x2, #1024
  add x15, x8, #2048
  ldr x24, [x4, #32]
  mov x26, x22
  ldr x17, [x3, #232]
  eor x29, x17, x1
  mov x22, x29
  ldr x13, [x3, #224]
  ldr x28, [x3, #240]
  ldr x19, [x4, #16]
  eor x13, x13, x19
  ldr x7, [x3, #264]
  ror x2, x13, #14
  str x2, [x3, #224]
  mov x1, x30
  eor x28, x28, x24
  eor x7, x7, x5
  ldr x11, [x4, #40]
  eor x17, x16, x11
  ldr x20, [x4, #48]
  ldr x19, [x4, #96]
  eor x16, x26, x17
  ror x23, x30, #21
  mov x9, x13
  ldr x6, [x3, #272]
  ldr x26, [x3, #256]
  mov x24, x28
  eor x13, x26, x20
  eor x1, x1, x13
  str x29, [x3, #232]
  ldr x20, [x4, #64]
  ldr x21, [x3, #288]
  ror x28, x28, #44
  ror x29, x7, #61
  ldr x5, [x3, #280]
  ldr x2, [x3, #384]
  eor x11, x5, x25
  ldr x30, [x3, #296]
  ldr x5, [x4, #80]
  str x28, [x3, #240]
  ldr x27, [x4, #104]
  eor x25, x6, x20
  eor x12, x24, x11
  eor x20, x22, x25
  ror x25, x25, #28
  ror x26, x11, #20
  str x29, [x3, #264]
  ldr x29, [x4, #112]
  ror x28, x13, #45
  ldr x24, [x4, #88]
  eor x24, x30, x24
  eor x22, x21, x5
  ror x5, x22, #25
  str x5, [x3, #288]
  ror x21, x17, #3
  eor x11, x9, x7
  FASTP_ADR x9, Lkem_neon_rounds
  str x28, [x3, #256]
  ldr x6, [x3, #328]
  str x25, [x3, #272]
  str x21, [x3, #248]
  ldr x30, [x3, #320]
  eor x16, x16, x22
  str x23, [x3, #216]
  eor x22, x30, x29
  ldr x28, [x3, #376]
  ldr x29, [x3, #304]
  eor x21, x29, x19
  ror x19, x28, #41
  eor x17, x10, x27
  ldr x27, [x4, #120]
  ldr x7, [x3, #344]
  ror x29, x17, #1
  ldr x10, [x4, #128]
  ror x4, x21, #18
  eor x12, x12, x22
  eor x5, x6, x27
  eor x1, x1, x24
  str x26, [x3, #280]
  eor x13, x20, x17
  eor x6, x11, x21
  eor x11, x6, x7
  ror x20, x7, #56
  eor x16, x16, x5
  str x19, [x3, #376]
  str x20, [x3, #344]
  ror x30, x22, #6
  ldr x27, [x3, #360]
  ror x6, x27, #36
  ldr x25, [x3, #336]
  eor x17, x25, x10
  eor x1, x1, x17
  eor x12, x12, x27
  ror x21, x17, #15
  str x29, [x3, #312]
  ror x23, x24, #8
  eor x11, x11, x2
  eor x1, x1, x28
  ldr x25, [x3, #352]
  ror x22, x2, #2
  ldr x24, [x3, #368]
  ldr x28, [x3, #400]
  eor x12, x12, x28
  ldr x20, [x3, #392]
  ror x17, x20, #62
  str x6, [x3, #360]
  str x21, [x3, #336]
  ror x7, x28, #55
  ror x5, x5, #10
  str x5, [x3, #328]
  eor x19, x13, x25
  eor x10, x19, x20
  str x23, [x3, #296]
  ror x29, x24, #39
  str x17, [x3, #392]
  str x4, [x3, #304]
  ror x28, x25, #27
  str x29, [x3, #368]
  str x7, [x3, #400]
  str x22, [x3, #384]
  str x28, [x3, #352]
  str x30, [x3, #320]
  eor x16, x16, x24
  FASTP_ADR x5, Lkem_neon_row3_with_factors
  mov x4, #8
  .p2align 4
Lfastpq_kem_row3_with_neon_loop:
  eor x7, x10, x16, ror #63
  ldp q28, q26, [x14, #-544]
  uzp1 v9.8h, v28.8h, v26.8h
  eor x17, x11, x12, ror #63
  ldp q24, q17, [x14, #-576]
  ldr x20, [x3, #256]
  ldp q25, q18, [x14, #32]
  ldp q22, q23, [x8, #-992]
  eor x2, x16, x11, ror #63
  ldp q21, q3, [x8, #-1024]
  eor x26, x2, x20, ror #19
  eor x6, x12, x1, ror #63
  eor x13, x1, x10, ror #63
  ldr x29, [x3, #208]
  eor x23, x6, x29
  ldr x11, [x3, #288]
  ldr x21, [x3, #280]
  ldr x19, [x3, #352]
  uzp1 v19.8h, v24.8h, v17.8h
  smull v1.4s, v19.4h, v21.4h
  ldr x27, [x3, #400]
  eor x29, x7, x27, ror #9
  ldp q30, q8, [x14, #608]
  bic x12, x26, x23, ror #44
  ldp q31, q29, [x14, #576]
  ldp q4, q7, [x8, #-960]
  ldr x22, [x3, #304]
  uzp2 v16.8h, v28.8h, v26.8h
  uzp2 v26.8h, v25.8h, v18.8h
  eor x12, x12, x29, ror #30
  ror x20, x12, #20
  smull2 v27.4s, v9.8h, v23.8h
  smull v2.4s, v9.4h, v22.4h
  ldr x16, [x3, #336]
  bic x25, x23, x29, ror #50
  eor x24, x13, x22, ror #46
  bic x28, x24, x26, ror #63
  uzp1 v28.8h, v30.8h, v8.8h
  eor x10, x17, x19, ror #37
  ldp q6, q20, [x14]
  smull2 v5.4s, v9.8h, v22.8h
  bic x19, x29, x10, ror #57
  bic x1, x10, x24, ror #42
  smull v23.4s, v9.4h, v23.4h
  ldr x22, [x9]
  eor x10, x25, x10, ror #43
  eor x27, x23, x28, ror #21
  eor x28, x6, x11, ror #39
  eor x1, x1, x26, ror #41
  eor x27, x27, x22
  stp x27, x1, [x3]
  ldr x29, [x3, #384]
  eor x22, x13, x29, ror #62
  uzp2 v24.8h, v24.8h, v17.8h
  smlal2 v27.4s, v16.8h, v22.8h
  eor x19, x19, x24, ror #35
  ror x11, x19, #50
  smull v17.4s, v19.4h, v3.4h
  eor x30, x2, x16, ror #49
  smlal v2.4s, v16.4h, v7.4h
  ldr x25, [x3, #232]
  smlal v23.4s, v16.4h, v22.4h
  mov x24, x27
  uzp2 v22.8h, v6.8h, v20.8h
  eor x29, x17, x25
  str x12, [x3, #32]
  ldr x12, [x3, #368]
  eor x21, x7, x21, ror #44
  ldr x23, [x3, #216]
  bic x25, x28, x21, ror #47
  eor x16, x25, x29, ror #39
  bic x27, x29, x22, ror #31
  uzp1 v25.8h, v25.8h, v18.8h
  bic x25, x30, x28, ror #42
  smlal2 v5.4s, v16.8h, v7.8h
  smull2 v18.4s, v19.8h, v3.8h
  ldr x26, [x3, #312]
  uzp2 v3.8h, v31.8h, v29.8h
  smlal v1.4s, v24.4h, v4.4h
  uzp2 v7.8h, v30.8h, v8.8h
  ror x1, x1, #43
  smlal v17.4s, v24.4h, v21.4h
  eor x25, x25, x21, ror #25
  stp x16, x25, [x3, #40]
  eor x16, x24, x16, ror #61
  bic x29, x21, x29, ror #56
  eor x24, x6, x12, ror #25
  uzp1 v30.8h, v31.8h, v29.8h
  eor x1, x1, x25, ror #19
  eor x21, x27, x30, ror #47
  ldp q29, q16, [x8, #32]
  ldp q9, q8, [x8]
  bic x12, x22, x30, ror #16
  ldr x25, [x3, #360]
  eor x12, x12, x28, ror #58
  stp x19, x10, [x3, #16]
  smull2 v31.4s, v19.8h, v21.8h
  eor x11, x11, x12, ror #3
  smlal2 v27.4s, v25.8h, v16.8h
  ldr x27, [x3, #264]
  eor x25, x7, x25, ror #28
  uzp1 v6.8h, v6.8h, v20.8h
  bic x30, x24, x25, ror #10
  eor x28, x17, x26, ror #63
  eor x26, x13, x27, ror #3
  ldp q20, q19, [x8, #64]
  mov x19, x10
  eor x10, x19, x21, ror #36
  smlal v1.4s, v6.4h, v9.4h
  ldr x19, [x3, #344]
  smlal v2.4s, v25.4h, v29.4h
  eor x23, x2, x23, ror #43
  eor x27, x29, x22, ror #23
  str x27, [x3, #72]
  stp x12, x21, [x3, #56]
  smlal2 v5.4s, v25.8h, v29.8h
  eor x29, x30, x28, ror #57
  bic x21, x28, x26, ror #19
  smlal2 v18.4s, v24.8h, v21.8h
  bic x22, x26, x23, ror #5
  bic x28, x25, x28, ror #47
  eor x30, x22, x24, ror #52
  smlal2 v5.4s, v26.8h, v19.8h
  add x8, x8, #96
  eor x12, x20, x27, ror #44
  eor x27, x28, x26, ror #2
  eor x20, x21, x23, ror #24
  ldr x21, [x3, #224]
  bic x22, x23, x24, ror #47
  eor x23, x22, x25, ror #57
  ldr x24, [x3, #296]
  eor x22, x2, x24, ror #56
  smlal v23.4s, v25.4h, v16.4h
  ldr x26, [x3, #248]
  smlal v23.4s, v26.4h, v29.4h
  str x30, [x3, #112]
  eor x25, x1, x27, ror #56
  eor x12, x12, x30, ror #58
  smlal v17.4s, v6.4h, v8.4h
  eor x19, x13, x19, ror #8
  smlal2 v31.4s, v24.8h, v4.8h
  bic x28, x19, x22, ror #5
  ldp q4, q16, [x15, #-992]
  smlal2 v31.4s, v6.8h, v9.8h
  smlal v2.4s, v26.4h, v19.4h
  ldr x30, [x3, #240]
  eor x24, x7, x30, ror #20
  eor x1, x6, x26, ror #61
  eor x16, x16, x20, ror #39
  ldp q21, q24, [x15, #-960]
  eor x28, x28, x1, ror #43
  smlal2 v18.4s, v6.8h, v8.8h
  smlal v2.4s, v28.4h, v4.4h
  stp x29, x23, [x3, #96]
  stp x20, x27, [x3, #80]
  smlal v23.4s, v28.4h, v16.4h
  ldr x27, [x3, #392]
  bic x26, x22, x1, ror #38
  smlal2 v27.4s, v26.8h, v29.8h
  eor x20, x17, x27, ror #2
  smlal2 v5.4s, v28.8h, v4.8h
  eor x10, x10, x23, ror #63
  smlal2 v18.4s, v22.8h, v9.8h
  bic x30, x24, x20, ror #35
  eor x11, x11, x29, ror #46
  smlal2 v31.4s, v22.8h, v20.8h
  bic x27, x20, x19, ror #41
  bic x1, x1, x24, ror #9
  eor x23, x26, x24, ror #47
  eor x19, x30, x19, ror #12
  ldp q6, q29, [x15, #-1024]
  eor x29, x13, x21, ror #50
  smlal v1.4s, v22.4h, v20.4h
  eor x24, x27, x22, ror #46
  stp x23, x28, [x3, #120]
  smlal2 v27.4s, v28.8h, v16.8h
  smlal2 v27.4s, v7.8h, v4.8h
  eor x21, x16, x23, ror #54
  ldr x30, [x3, #272]
  smlal v17.4s, v22.4h, v9.4h
  smlal2 v31.4s, v30.8h, v6.8h
  eor x27, x17, x30, ror #36
  bic x30, x27, x29, ror #57
  eor x13, x10, x19, ror #37
  ldr x26, [x3, #328]
  eor x22, x1, x20, ror #44
  smlal v2.4s, v7.4h, v24.4h
  eor x17, x6, x26, ror #54
  ldr x26, [x9, #8]
  eor x1, x12, x22, ror #28
  smlal v1.4s, v30.4h, v6.4h
  ldr x16, [x3, #376]
  smlal2 v5.4s, v7.8h, v24.8h
  eor x20, x25, x28, ror #49
  ldr x25, [x3, #320]
  eor x10, x7, x25, ror #58
  bic x7, x10, x27, ror #48
  smlal v23.4s, v7.4h, v4.4h
  eor x23, x11, x24, ror #8
  bic x11, x17, x10, ror #2
  ldr x12, [x3]
  stp x24, x19, [x3, #136]
  uzp1 v28.8h, v2.8h, v23.8h
  eor x24, x2, x16, ror #23
  mul v20.8h, v28.8h, v0.h[1]
  smlal v17.4s, v30.4h, v29.4h
  bic x19, x24, x17, ror #25
  eor x25, x30, x24, ror #53
  ldr x28, [x3, #144]
  eor x2, x19, x10, ror #27
  smlal2 v18.4s, v30.8h, v29.8h
  bic x30, x29, x24, ror #60
  ldr q4, [x5, #96]
  eor x16, x1, x25, ror #9
  uzp1 v26.8h, v5.8h, v27.8h
  add x14, x14, #64
  smlal v17.4s, v3.4h, v6.4h
  str x25, [x3, #192]
  eor x19, x7, x29, ror #41
  smlal v2.4s, v20.4h, v0.h[0]
  eor x21, x21, x19, ror #25
  eor x17, x30, x17, ror #21
  stp x2, x17, [x3, #176]
  eor x11, x11, x27, ror #50
  mul v7.8h, v26.8h, v0.h[1]
  smlal v1.4s, v3.4h, v21.4h
  stp x19, x11, [x3, #160]
  ldr x30, [x3, #48]
  smlal v5.4s, v7.4h, v0.h[0]
  eor x25, x13, x17, ror #2
  eor x6, x25, x21, ror #63
  ldr x7, [x3, #192]
  ldr x29, [x3, #128]
  ldr x10, [x3, #96]
  eor x1, x23, x2, ror #62
  eor x24, x6, x7, ror #9
  smlal2 v31.4s, v3.8h, v21.8h
  smlal2 v18.4s, v3.8h, v6.8h
  eor x20, x20, x11, ror #23
  eor x13, x21, x1, ror #63
  eor x7, x16, x20, ror #63
  eor x23, x7, x12
  eor x17, x20, x25, ror #63
  eor x2, x1, x16, ror #63
  smlal2 v23.4s, v20.8h, v0.h[0]
  eor x28, x2, x28, ror #37
  smlal2 v27.4s, v7.8h, v0.h[0]
  eor x19, x13, x30, ror #19
  bic x20, x19, x23, ror #44
  eor x12, x20, x24, ror #30
  bic x27, x23, x24, ror #50
  uzp1 v6.8h, v31.8h, v18.8h
  uzp1 v7.8h, v1.8h, v17.8h
  mul v22.8h, v7.8h, v0.h[1]
  smlal v1.4s, v22.4h, v0.h[0]
  eor x11, x17, x10, ror #46
  bic x21, x11, x19, ror #63
  str x22, [x3, #152]
  ldr x22, [x3, #8]
  smlal2 v17.4s, v22.8h, v0.h[0]
  eor x30, x23, x21, ror #21
  eor x25, x30, x26
  mov x16, x25
  bic x24, x24, x28, ror #57
  eor x20, x24, x11, ror #35
  mul v22.8h, v6.8h, v0.h[1]
  bic x26, x28, x11, ror #42
  ldr x30, [x3, #80]
  eor x1, x26, x19, ror #41
  stp x25, x1, [x3, #208]
  ldr x23, [x3, #72]
  eor x23, x6, x23, ror #44
  smlal v31.4s, v22.4h, v0.h[0]
  smlal2 v18.4s, v22.8h, v0.h[0]
  ldr x25, [x3, #24]
  eor x24, x27, x28, ror #43
  eor x21, x2, x25
  trn2 v20.8h, v5.8h, v27.8h
  ror x11, x20, #50
  trn2 v7.8h, v2.8h, v23.8h
  ldr x26, [x3, #160]
  trn1 v24.4s, v7.4s, v20.4s
  ldr q5, [x5, #16]
  trn2 v9.4s, v7.4s, v20.4s
  sub v6.8h, v24.8h, v9.8h
  mov x10, x24
  str x12, [x3, #240]
  ldr x25, [x3, #176]
  add v22.8h, v24.8h, v9.8h
  trn2 v30.2d, v22.2d, v6.2d
  eor x19, x13, x29, ror #49
  sqrdmulh v29.8h, v30.8h, v5.8h
  trn2 v17.8h, v1.8h, v17.8h
  eor x25, x17, x25, ror #62
  bic x28, x25, x19, ror #16
  eor x30, x7, x30, ror #39
  bic x29, x30, x23, ror #47
  bic x27, x19, x30, ror #42
  eor x29, x29, x21, ror #39
  eor x27, x27, x23, ror #25
  stp x29, x27, [x3, #248]
  ldr q26, [x5, #48]
  ror x1, x1, #43
  eor x30, x28, x30, ror #58
  ror x12, x12, #20
  eor x16, x16, x29, ror #61
  trn2 v21.8h, v31.8h, v18.8h
  trn1 v1.4s, v17.4s, v21.4s
  trn2 v24.4s, v17.4s, v21.4s
  sub v2.8h, v1.8h, v24.8h
  ldr q25, [x5]
  stp x20, x24, [x3, #224]
  eor x11, x11, x30, ror #3
  mul v27.8h, v30.8h, v25.8h
  add v31.8h, v1.8h, v24.8h
  bic x20, x21, x25, ror #31
  eor x20, x20, x19, ror #47
  ldr x19, [x3, #152]
  eor x22, x13, x22, ror #43
  stp x30, x20, [x3, #264]
  mls v27.8h, v29.8h, v0.h[0]
  ldr x24, [x3, #56]
  eor x29, x7, x26, ror #25
  bic x28, x23, x21, ror #56
  eor x26, x6, x19, ror #28
  eor x28, x28, x25, ror #23
  eor x25, x17, x24, ror #3
  str x28, [x3, #280]
  trn1 v24.2d, v22.2d, v6.2d
  add x15, x15, #96
  ldr x23, [x3, #104]
  eor x21, x2, x23, ror #63
  eor x12, x12, x28, ror #44
  bic x28, x21, x25, ror #19
  eor x10, x10, x20, ror #36
  bic x30, x25, x22, ror #5
  bic x24, x29, x26, ror #10
  bic x23, x22, x29, ror #47
  eor x19, x28, x22, ror #24
  ldr x20, [x3, #136]
  eor x28, x23, x26, ror #57
  bic x26, x26, x21, ror #47
  trn2 v7.2d, v31.2d, v2.2d
  sqrdmulh v19.8h, v7.8h, v5.8h
  mul v29.8h, v7.8h, v25.8h
  ldr x23, [x3, #32]
  trn1 v22.2d, v31.2d, v2.2d
  mls v29.8h, v19.8h, v0.h[0]
  add v1.8h, v22.8h, v29.8h
  add v8.8h, v24.8h, v27.8h
  sub v17.8h, v24.8h, v27.8h
  uzp2 v31.4s, v8.4s, v17.4s
  eor x22, x24, x21, ror #57
  sqrdmulh v3.8h, v31.8h, v26.8h
  eor x24, x26, x25, ror #2
  eor x25, x30, x29, ror #52
  str x25, [x3, #320]
  sub v30.8h, v22.8h, v29.8h
  eor x23, x6, x23, ror #20
  eor x16, x16, x19, ror #39
  eor x10, x10, x28, ror #63
  ldr q29, [x5, #32]
  mul v18.8h, v31.8h, v29.8h
  ldr q5, [x5, #64]
  uzp1 v2.4s, v8.4s, v17.4s
  stp x22, x28, [x3, #304]
  ldr x28, [x3, #40]
  ldr x21, [x3, #88]
  eor x30, x7, x28, ror #61
  stp x19, x24, [x3, #288]
  uzp2 v6.4s, v1.4s, v30.4s
  eor x1, x1, x27, ror #19
  mls v18.8h, v3.8h, v0.h[0]
  sqrdmulh v7.8h, v6.8h, v26.8h
  eor x26, x13, x21, ror #56
  bic x29, x26, x30, ror #38
  ldr x19, [x3, #184]
  eor x28, x17, x20, ror #8
  bic x21, x28, x26, ror #5
  eor x11, x11, x22, ror #46
  eor x1, x1, x24, ror #56
  eor x24, x21, x30, ror #43
  ldr q21, [x5, #80]
  eor x22, x2, x19, ror #2
  eor x29, x29, x23, ror #47
  bic x27, x22, x28, ror #41
  bic x21, x23, x22, ror #35
  eor x21, x21, x28, ror #12
  bic x20, x30, x23, ror #9
  eor x19, x20, x22, ror #44
  ldr x23, [x3, #112]
  stp x29, x24, [x3, #328]
  eor x27, x27, x26, ror #46
  mul v19.8h, v6.8h, v29.8h
  eor x28, x6, x23, ror #58
  add v3.8h, v2.8h, v18.8h
  sqrdmulh v23.8h, v3.8h, v21.8h
  eor x22, x10, x21, ror #37
  ldr x26, [x3, #120]
  eor x6, x7, x26, ror #54
  sub v6.8h, v2.8h, v18.8h
  eor x7, x16, x29, ror #54
  mul v28.8h, v6.8h, v4.8h
  eor x30, x11, x27, ror #8
  stp x27, x21, [x3, #344]
  eor x21, x12, x25, ror #58
  str x19, [x3, #360]
  eor x10, x1, x24, ror #49
  bic x26, x6, x28, ror #2
  ldr x16, [x3, #64]
  ldr q8, [x5, #112]
  sqrdmulh v9.8h, v6.8h, v8.8h
  eor x11, x2, x16, ror #36
  bic x29, x28, x11, ror #48
  mls v19.8h, v7.8h, v0.h[0]
  uzp1 v22.4s, v1.4s, v30.4s
  eor x24, x26, x11, ror #50
  ldr x20, [x3, #168]
  mul v17.8h, v3.8h, v5.8h
  add v21.8h, v22.8h, v19.8h
  mls v17.8h, v23.8h, v0.h[0]
  eor x16, x13, x20, ror #23
  add x9, x9, #16
  eor x27, x21, x19, ror #28
  ldr x26, [x3, #16]
  eor x12, x17, x26, ror #50
  bic x26, x11, x12, ror #57
  eor x2, x26, x16, ror #53
  eor x20, x29, x12, ror #41
  sub v16.8h, v22.8h, v19.8h
  add v7.8h, v21.8h, v17.8h
  bic x25, x12, x16, ror #60
  eor x25, x25, x6, ror #21
  str x2, [x3, #400]
  eor x1, x10, x24, ror #23
  mls v28.8h, v9.8h, v0.h[0]
  add v26.8h, v16.8h, v28.8h
  eor x10, x22, x25, ror #2
  bic x26, x16, x6, ror #25
  eor x23, x26, x28, ror #27
  eor x11, x30, x23, ror #62
  stp x20, x24, [x3, #368]
  eor x16, x7, x20, ror #25
  stp x23, x25, [x3, #384]
  sub v31.8h, v16.8h, v28.8h
  sub v4.8h, v21.8h, v17.8h
  eor x12, x27, x2, ror #9
  stp q4, q31, [x0, #32]
  stp q7, q26, [x0]
  add x0, x0, #64
  subs x4, x4, #1
  b.ne Lfastpq_kem_row3_with_neon_loop
  ldp x19, x20, [sp, #0]
  ldp x21, x22, [sp, #16]
  ldp x23, x24, [sp, #32]
  ldp x25, x26, [sp, #48]
  ldp x27, x28, [sp, #64]
  ldp x29, x30, [sp, #80]
  ldp d8, d9, [sp, #96]
  add sp, sp, #112
  .cfi_def_cfa 31, 0
  .cfi_restore 19
  .cfi_restore 20
  .cfi_restore 21
  .cfi_restore 22
  .cfi_restore 23
  .cfi_restore 24
  .cfi_restore 25
  .cfi_restore 26
  .cfi_restore 27
  .cfi_restore 28
  .cfi_restore 29
  .cfi_restore 30
  .cfi_restore 72
  .cfi_restore 73
  ret
FASTP_END fastpq_kem_row3_with_neon

FASTP_TEXT fastpq_kem_row4_with_neon
/* A row of 4 products and four layers of the inverse NTT, times 2^-16. Interleaved with it, the block at x4 is added to the state at x3 + 208, and 16 rounds follow. For 0 <= a < 4096 and factors with |x| <= 17600, the results satisfy |x| <= 7778. */
  .p2align 6
FASTP_LOCAL fastpq_kem_row4_with_neon
  sub sp, sp, #128
  .cfi_def_cfa 31, 128
  stp x19, x20, [sp, #0]
  stp x21, x22, [sp, #16]
  stp x23, x24, [sp, #32]
  stp x25, x26, [sp, #48]
  stp x27, x28, [sp, #64]
  stp x29, x30, [sp, #80]
  stp d8, d9, [sp, #96]
  stp d10, d11, [sp, #112]
  .cfi_offset 19, -128
  .cfi_offset 20, -120
  .cfi_offset 21, -112
  .cfi_offset 22, -104
  .cfi_offset 23, -96
  .cfi_offset 24, -88
  .cfi_offset 25, -80
  .cfi_offset 26, -72
  .cfi_offset 27, -64
  .cfi_offset 28, -56
  .cfi_offset 29, -48
  .cfi_offset 30, -40
  .cfi_offset 72, -32
  .cfi_offset 73, -24
  .cfi_offset 74, -16
  .cfi_offset 75, -8
  ldr x5, [x4, #80]
  ldr x29, [x4]
  ldr x19, [x4, #24]
  add x9, x2, #1024
  ldr x13, [x4, #40]
  ldr x17, [x3, #232]
  ldr x30, [x3, #208]
  add x8, x1, #576
  add x15, x8, #1728
  ldr x22, [x3, #216]
  FASTP_ADR x10, Lkem_neon_rounds
  eor x26, x17, x19
  eor x20, x30, x29
  str x20, [x3, #208]
  ldr x6, [x3, #240]
  mov x1, x26
  ldr x14, [x4, #8]
  ldr x27, [x3, #224]
  add x2, x9, #2048
  ldr x21, [x3, #272]
  ldr x25, [x4, #32]
  ldr x28, [x4, #16]
  ldr x17, [x3, #280]
  eor x24, x27, x28
  ldr x11, [x3, #248]
  eor x14, x22, x14
  mov x27, x14
  eor x29, x6, x25
  ldr x12, [x4, #88]
  mov x16, x20
  eor x22, x11, x13
  ldr x30, [x4, #48]
  ldr x23, [x4, #56]
  FASTP_ADR x19, Lkem_neon_row4_with
  ldr q0, [x19]
  mov x11, x24
  ldr x7, [x3, #256]
  eor x30, x7, x30
  eor x7, x27, x30
  ror x13, x24, #14
  eor x27, x16, x22
  mov x19, x29
  ldr x28, [x3, #288]
  ror x25, x22, #3
  str x25, [x3, #248]
  str x26, [x3, #232]
  eor x5, x28, x5
  str x13, [x3, #224]
  ldr x22, [x4, #64]
  eor x21, x21, x22
  ror x14, x14, #21
  str x14, [x3, #216]
  ldr x16, [x3, #264]
  ldr x22, [x4, #112]
  ror x26, x5, #25
  ldr x25, [x3, #296]
  eor x12, x25, x12
  ldr x13, [x4, #72]
  eor x28, x17, x13
  eor x17, x16, x23
  ror x24, x30, #45
  ror x6, x21, #28
  eor x1, x1, x21
  eor x21, x7, x12
  ror x30, x28, #20
  str x30, [x3, #280]
  str x6, [x3, #272]
  ror x29, x29, #44
  str x29, [x3, #240]
  str x24, [x3, #256]
  ldr x14, [x3, #304]
  str x26, [x3, #288]
  ldr x30, [x4, #120]
  ldr x7, [x4, #104]
  ror x6, x12, #8
  eor x29, x27, x5
  ldr x13, [x3, #320]
  ldr x25, [x3, #312]
  eor x7, x25, x7
  ldr x20, [x3, #368]
  eor x28, x19, x28
  eor x19, x13, x22
  ldr x25, [x4, #96]
  eor x14, x14, x25
  ror x25, x7, #1
  eor x11, x11, x17
  ror x27, x14, #18
  ldr x23, [x3, #336]
  ldr x26, [x3, #328]
  ldr x13, [x3, #352]
  str x25, [x3, #312]
  ldr x24, [x3, #392]
  eor x11, x11, x14
  str x6, [x3, #296]
  ldr x6, [x3, #360]
  ldr x5, [x4, #128]
  eor x1, x1, x7
  ror x16, x17, #61
  eor x25, x23, x5
  ror x12, x25, #15
  str x12, [x3, #336]
  str x27, [x3, #304]
  eor x21, x21, x25
  ror x17, x6, #36
  eor x14, x26, x30
  ldr x22, [x3, #376]
  ror x23, x14, #10
  eor x30, x29, x14
  eor x1, x1, x13
  ror x5, x13, #27
  eor x4, x28, x19
  eor x27, x4, x6
  ldr x28, [x3, #344]
  ldr x25, [x3, #400]
  ror x26, x19, #6
  str x26, [x3, #320]
  ror x14, x22, #41
  str x16, [x3, #264]
  ldr x4, [x3, #384]
  ror x12, x4, #2
  ror x13, x28, #56
  ror x26, x24, #62
  eor x19, x27, x25
  str x26, [x3, #392]
  eor x16, x30, x20
  str x12, [x3, #384]
  eor x6, x21, x22
  str x17, [x3, #360]
  eor x26, x11, x28
  eor x11, x26, x4
  ror x7, x25, #55
  str x7, [x3, #400]
  str x5, [x3, #352]
  str x23, [x3, #328]
  ror x27, x20, #39
  str x27, [x3, #368]
  str x14, [x3, #376]
  eor x1, x1, x24
  str x13, [x3, #344]
  FASTP_ADR x14, Lkem_neon_row4_with_factors
  mov x4, #8
  .p2align 4
Lfastpq_kem_row4_with_neon_loop:
  ldp q3, q18, [x8, #-544]
  eor x5, x6, x1, ror #63
  ldp q22, q27, [x9, #-992]
  ldp q30, q9, [x8, #32]
  eor x17, x19, x6, ror #63
  ldp q17, q29, [x8, #-576]
  eor x12, x16, x11, ror #63
  ldp q11, q19, [x8]
  ldr x23, [x3, #400]
  ldr x21, [x3, #256]
  ldr x22, [x3, #208]
  eor x27, x17, x22
  eor x7, x1, x16, ror #63
  eor x24, x7, x23, ror #9
  uzp1 v6.8h, v11.8h, v19.8h
  uzp1 v7.8h, v3.8h, v18.8h
  smull v2.4s, v7.4h, v22.4h
  smull2 v5.4s, v7.8h, v22.8h
  ldr x29, [x3, #288]
  ldp q4, q31, [x9, #-960]
  uzp2 v18.8h, v3.8h, v18.8h
  ldp q26, q28, [x8, #608]
  bic x30, x27, x24, ror #50
  eor x13, x11, x19, ror #63
  ldp q21, q20, [x9, #-1024]
  ldr x28, [x3, #304]
  ldp q10, q1, [x8, #576]
  uzp2 v16.8h, v17.8h, v29.8h
  eor x21, x12, x21, ror #19
  eor x28, x5, x28, ror #46
  bic x11, x21, x27, ror #44
  ldr x20, [x3, #352]
  eor x22, x13, x20, ror #37
  smull v23.4s, v7.4h, v27.4h
  bic x16, x28, x21, ror #63
  ldr x25, [x10]
  uzp1 v8.8h, v17.8h, v29.8h
  smlal v2.4s, v18.4h, v31.4h
  smull v17.4s, v8.4h, v20.4h
  ldr x20, [x3, #280]
  bic x6, x22, x28, ror #42
  eor x23, x6, x21, ror #41
  eor x19, x11, x24, ror #30
  str x19, [x3, #32]
  smlal v23.4s, v18.4h, v22.4h
  eor x26, x17, x29, ror #39
  eor x21, x30, x22, ror #43
  uzp1 v25.8h, v30.8h, v9.8h
  eor x27, x27, x16, ror #21
  eor x16, x27, x25
  eor x29, x7, x20, ror #44
  bic x20, x26, x29, ror #47
  stp x16, x23, [x3]
  uzp2 v3.8h, v10.8h, v1.8h
  mov x1, x21
  bic x24, x24, x22, ror #57
  smlal2 v5.4s, v18.8h, v31.8h
  ldr x6, [x3, #336]
  eor x22, x12, x6, ror #49
  smull2 v27.4s, v7.8h, v27.8h
  smlal2 v27.4s, v18.8h, v22.8h
  uzp2 v7.8h, v26.8h, v28.8h
  ldp q29, q24, [x9, #32]
  ldr x6, [x3, #232]
  eor x27, x13, x6
  eor x25, x20, x27, ror #39
  eor x24, x24, x28, ror #35
  ror x11, x24, #50
  stp x24, x21, [x3, #16]
  uzp1 v28.8h, v26.8h, v28.8h
  smull2 v31.4s, v8.8h, v21.8h
  ror x19, x19, #20
  smull2 v18.4s, v8.8h, v20.8h
  bic x30, x22, x26, ror #42
  uzp2 v26.8h, v30.8h, v9.8h
  uzp1 v30.8h, v10.8h, v1.8h
  smull v1.4s, v8.4h, v21.4h
  ldr x21, [x3, #384]
  eor x24, x30, x29, ror #25
  bic x29, x29, x27, ror #56
  stp x25, x24, [x3, #40]
  eor x21, x5, x21, ror #62
  smlal v23.4s, v25.4h, v24.4h
  bic x28, x21, x22, ror #16
  ror x6, x23, #43
  ldr x23, [x3, #264]
  smlal2 v31.4s, v16.8h, v4.8h
  bic x30, x27, x21, ror #31
  ldp q9, q8, [x9, #64]
  eor x28, x28, x26, ror #58
  eor x11, x11, x28, ror #3
  smlal v1.4s, v16.4h, v4.4h
  ldr x27, [x3, #296]
  smlal2 v18.4s, v16.8h, v21.8h
  eor x22, x30, x22, ror #47
  stp x28, x22, [x3, #56]
  ldr x28, [x3, #360]
  ldr x30, [x3, #312]
  smlal v2.4s, v25.4h, v29.4h
  eor x30, x13, x30, ror #63
  eor x1, x1, x22, ror #36
  smlal v17.4s, v16.4h, v21.4h
  eor x26, x12, x27, ror #56
  ldp q20, q16, [x15, #-544]
  uzp2 v22.8h, v11.8h, v19.8h
  eor x23, x5, x23, ror #3
  eor x20, x16, x25, ror #61
  eor x25, x29, x21, ror #23
  eor x6, x6, x24, ror #19
  ldp q11, q10, [x9]
  smlal2 v31.4s, v6.8h, v11.8h
  smlal2 v5.4s, v25.8h, v29.8h
  ldp q19, q4, [x15, #-576]
  smlal v23.4s, v26.4h, v29.4h
  ldr x29, [x3, #368]
  ldr x16, [x3, #216]
  eor x27, x12, x16, ror #43
  eor x24, x17, x29, ror #25
  smlal v1.4s, v6.4h, v11.4h
  smlal2 v5.4s, v26.8h, v8.8h
  uzp2 v21.8h, v19.8h, v4.8h
  bic x29, x27, x24, ror #47
  eor x21, x7, x28, ror #28
  bic x28, x21, x30, ror #47
  eor x22, x28, x23, ror #2
  bic x16, x30, x23, ror #19
  bic x23, x23, x27, ror #5
  eor x19, x19, x25, ror #44
  eor x16, x16, x27, ror #24
  smlal2 v18.4s, v6.8h, v10.8h
  smlal2 v27.4s, v25.8h, v24.8h
  str x25, [x3, #72]
  eor x23, x23, x24, ror #52
  ldr x25, [x3, #392]
  smlal v1.4s, v22.4h, v9.4h
  bic x28, x24, x21, ror #10
  eor x6, x6, x22, ror #56
  smlal v2.4s, v26.4h, v8.4h
  uzp1 v4.8h, v19.8h, v4.8h
  ldp q19, q8, [x2, #-992]
  smlal v23.4s, v28.4h, v8.4h
  eor x28, x28, x30, ror #57
  str x23, [x3, #112]
  smlal v2.4s, v28.4h, v19.4h
  ldr x24, [x3, #240]
  stp x16, x22, [x3, #80]
  ldr x30, [x3, #344]
  uzp2 v24.8h, v20.8h, v16.8h
  smlal2 v5.4s, v28.8h, v19.8h
  eor x19, x19, x23, ror #58
  ldr x27, [x3, #248]
  eor x23, x17, x27, ror #61
  eor x16, x20, x16, ror #39
  bic x27, x26, x23, ror #38
  smlal2 v27.4s, v26.8h, v29.8h
  eor x22, x13, x25, ror #2
  eor x11, x11, x28, ror #46
  smlal v17.4s, v6.4h, v10.4h
  eor x25, x29, x21, ror #57
  smlal v17.4s, v22.4h, v11.4h
  eor x24, x7, x24, ror #20
  eor x20, x5, x30, ror #8
  ldp q29, q26, [x2, #-960]
  smlal2 v18.4s, v22.8h, v11.8h
  ldr x30, [x3, #272]
  smlal2 v31.4s, v22.8h, v9.8h
  ldp q9, q25, [x2, #32]
  eor x1, x1, x25, ror #63
  ldp q6, q10, [x2, #-1024]
  uzp1 v20.8h, v20.8h, v16.8h
  smlal v1.4s, v30.4h, v6.4h
  eor x30, x13, x30, ror #36
  bic x21, x22, x20, ror #41
  smlal v2.4s, v7.4h, v26.4h
  smlal v23.4s, v7.4h, v19.4h
  stp x28, x25, [x3, #96]
  bic x29, x20, x26, ror #5
  smlal v2.4s, v20.4h, v9.4h
  ldr x13, [x3, #328]
  eor x26, x21, x26, ror #46
  eor x29, x29, x23, ror #43
  smlal v17.4s, v30.4h, v10.4h
  smlal2 v27.4s, v28.8h, v8.8h
  bic x28, x24, x22, ror #35
  eor x25, x27, x24, ror #47
  bic x24, x23, x24, ror #9
  ldr x21, [x3, #376]
  eor x12, x12, x21, ror #23
  eor x23, x17, x13, ror #54
  bic x21, x12, x23, ror #25
  smlal2 v5.4s, v7.8h, v26.8h
  smlal2 v5.4s, v20.8h, v9.8h
  ldr x27, [x3, #224]
  eor x5, x5, x27, ror #50
  eor x27, x28, x20, ror #12
  smlal2 v18.4s, v30.8h, v10.8h
  stp x26, x27, [x3, #136]
  eor x17, x6, x29, ror #49
  smlal2 v31.4s, v30.8h, v6.8h
  smlal2 v27.4s, v7.8h, v19.8h
  smlal2 v27.4s, v20.8h, v25.8h
  ldr x13, [x3, #320]
  ldp q8, q22, [x2, #64]
  eor x6, x7, x13, ror #58
  eor x20, x24, x22, ror #44
  smlal2 v5.4s, v24.8h, v22.8h
  bic x7, x6, x30, ror #48
  eor x11, x11, x26, ror #8
  stp x25, x29, [x3, #120]
  smlal2 v27.4s, v24.8h, v9.8h
  bic x24, x23, x6, ror #2
  smlal v23.4s, v20.4h, v25.4h
  eor x28, x7, x5, ror #41
  bic x13, x5, x12, ror #60
  eor x22, x13, x23, ror #21
  smlal v2.4s, v24.4h, v22.4h
  ldp q11, q7, [x2]
  eor x29, x1, x27, ror #37
  eor x7, x24, x30, ror #50
  eor x21, x21, x6, ror #27
  smlal v23.4s, v24.4h, v9.4h
  smlal2 v31.4s, v3.8h, v29.8h
  eor x27, x16, x25, ror #54
  stp x28, x7, [x3, #160]
  uzp1 v22.8h, v2.8h, v23.8h
  eor x23, x19, x20, ror #28
  smlal2 v18.4s, v3.8h, v6.8h
  mul v26.8h, v22.8h, v0.h[1]
  smlal v1.4s, v3.4h, v29.4h
  smlal v17.4s, v3.4h, v6.4h
  eor x1, x29, x22, ror #2
  eor x11, x11, x21, ror #62
  bic x6, x30, x5, ror #57
  eor x24, x6, x12, ror #53
  smlal v1.4s, v4.4h, v11.4h
  eor x30, x27, x28, ror #25
  smlal2 v31.4s, v4.8h, v11.8h
  eor x12, x23, x24, ror #9
  ldr x29, [x3, #96]
  eor x5, x17, x7, ror #23
  eor x13, x5, x1, ror #63
  ldr x28, [x3, #72]
  str x24, [x3, #192]
  eor x7, x12, x5, ror #63
  ldr x16, [x3, #48]
  ldr x6, [x3]
  ldr x19, [x3, #144]
  smlal v17.4s, v4.4h, v7.4h
  eor x12, x11, x12, ror #63
  eor x5, x30, x11, ror #63
  eor x24, x13, x29, ror #46
  eor x23, x5, x16, ror #19
  bic x29, x24, x23, ror #63
  ldr x27, [x3, #80]
  eor x6, x7, x6
  uzp1 v19.8h, v5.8h, v27.8h
  smlal v17.4s, v21.4h, v11.4h
  stp x21, x22, [x3, #176]
  str x20, [x3, #152]
  eor x29, x6, x29, ror #21
  smlal2 v18.4s, v4.8h, v7.8h
  smlal2 v18.4s, v21.8h, v11.8h
  ldr x16, [x10, #8]
  mul v11.8h, v19.8h, v0.h[1]
  eor x25, x12, x19, ror #37
  smlal2 v31.4s, v21.8h, v8.8h
  uzp1 v16.8h, v31.8h, v18.8h
  eor x17, x1, x30, ror #63
  eor x16, x29, x16
  ldr x30, [x3, #192]
  eor x21, x17, x30, ror #9
  bic x11, x21, x25, ror #57
  bic x1, x6, x21, ror #50
  smlal v1.4s, v21.4h, v8.4h
  eor x22, x1, x25, ror #43
  bic x30, x23, x6, ror #44
  ldr q25, [x14, #16]
  smlal2 v23.4s, v26.8h, v0.h[0]
  ldr x1, [x3, #24]
  eor x29, x11, x24, ror #35
  bic x20, x25, x24, ror #42
  eor x20, x20, x23, ror #41
  stp x16, x20, [x3, #208]
  smlal v5.4s, v11.4h, v0.h[0]
  eor x26, x30, x21, ror #30
  str x26, [x3, #240]
  smlal2 v27.4s, v11.8h, v0.h[0]
  smlal v2.4s, v26.4h, v0.h[0]
  trn2 v22.8h, v2.8h, v23.8h
  mul v6.8h, v16.8h, v0.h[1]
  ror x11, x29, #50
  uzp1 v2.8h, v1.8h, v17.8h
  ror x19, x26, #20
  ldr x25, [x3, #128]
  eor x24, x7, x27, ror #39
  mul v16.8h, v2.8h, v0.h[1]
  ror x6, x20, #43
  eor x25, x5, x25, ror #49
  smlal v1.4s, v16.4h, v0.h[0]
  eor x26, x12, x1
  smlal2 v18.4s, v6.8h, v0.h[0]
  trn2 v11.8h, v5.8h, v27.8h
  smlal2 v17.4s, v16.8h, v0.h[0]
  mov x1, x22
  stp x29, x22, [x3, #224]
  eor x23, x17, x28, ror #44
  bic x20, x24, x23, ror #47
  trn1 v3.4s, v22.4s, v11.4s
  trn2 v4.4s, v22.4s, v11.4s
  ldr x27, [x3, #152]
  bic x21, x25, x24, ror #42
  trn2 v8.8h, v1.8h, v17.8h
  smlal v31.4s, v6.4h, v0.h[0]
  sub v10.8h, v3.8h, v4.8h
  add v16.8h, v3.8h, v4.8h
  trn2 v19.8h, v31.8h, v18.8h
  trn1 v17.2d, v16.2d, v10.2d
  trn2 v27.4s, v8.4s, v19.4s
  trn2 v20.2d, v16.2d, v10.2d
  ldr x30, [x3, #8]
  eor x30, x5, x30, ror #43
  ldr x29, [x3, #56]
  eor x21, x21, x23, ror #25
  ldr x28, [x3, #176]
  eor x22, x20, x26, ror #39
  eor x28, x13, x28, ror #62
  sqrdmulh v11.8h, v17.8h, v0.h[3]
  ldr q3, [x14]
  bic x20, x26, x28, ror #31
  bic x26, x23, x26, ror #56
  mls v17.8h, v11.8h, v0.h[0]
  eor x20, x20, x25, ror #47
  eor x23, x26, x28, ror #23
  bic x28, x28, x25, ror #16
  stp x22, x21, [x3, #248]
  ldr x26, [x3, #104]
  trn1 v18.4s, v8.4s, v19.4s
  ldr x25, [x3, #32]
  eor x24, x28, x24, ror #58
  ldr x28, [x3, #160]
  eor x1, x1, x20, ror #36
  add v8.8h, v18.8h, v27.8h
  sub v4.8h, v18.8h, v27.8h
  trn2 v16.2d, v8.2d, v4.2d
  eor x6, x6, x21, ror #19
  stp x24, x20, [x3, #264]
  eor x16, x16, x22, ror #61
  eor x19, x19, x23, ror #44
  trn1 v1.2d, v8.2d, v4.2d
  sqrdmulh v2.8h, v20.8h, v25.8h
  str x23, [x3, #280]
  eor x11, x11, x24, ror #3
  mul v28.8h, v20.8h, v3.8h
  mls v28.8h, v2.8h, v0.h[0]
  eor x20, x7, x28, ror #25
  add x9, x9, #96
  add v27.8h, v17.8h, v28.8h
  sqrdmulh v30.8h, v1.8h, v0.h[3]
  ldr x21, [x3, #136]
  eor x29, x13, x29, ror #3
  add x15, x15, #64
  eor x23, x12, x26, ror #63
  eor x24, x13, x21, ror #8
  bic x26, x23, x29, ror #19
  sqrdmulh v11.8h, v16.8h, v25.8h
  ldr x21, [x3, #88]
  ldr q18, [x14, #48]
  add x8, x8, #64
  eor x22, x17, x27, ror #28
  bic x28, x22, x23, ror #47
  eor x28, x28, x29, ror #2
  eor x27, x26, x30, ror #24
  bic x26, x30, x20, ror #47
  bic x30, x29, x30, ror #5
  stp x27, x28, [x3, #288]
  add x2, x2, #96
  eor x16, x16, x27, ror #39
  bic x29, x20, x22, ror #10
  sub v9.8h, v17.8h, v28.8h
  uzp2 v29.4s, v27.4s, v9.4s
  eor x20, x30, x20, ror #52
  mul v23.8h, v16.8h, v3.8h
  eor x19, x19, x20, ror #58
  ldr q19, [x14, #32]
  eor x22, x26, x22, ror #57
  eor x27, x29, x23, ror #57
  stp x27, x22, [x3, #304]
  str x20, [x3, #320]
  mls v23.8h, v11.8h, v0.h[0]
  eor x11, x11, x27, ror #46
  mls v1.8h, v30.8h, v0.h[0]
  sub v10.8h, v1.8h, v23.8h
  sqrdmulh v16.8h, v29.8h, v18.8h
  add v24.8h, v1.8h, v23.8h
  ldr x23, [x3, #40]
  eor x23, x7, x23, ror #61
  ldr q1, [x14, #112]
  uzp2 v20.4s, v24.4s, v10.4s
  sqrdmulh v4.8h, v20.8h, v18.8h
  ldr x29, [x3, #184]
  eor x30, x12, x29, ror #2
  mul v3.8h, v29.8h, v19.8h
  eor x25, x17, x25, ror #20
  bic x27, x25, x30, ror #35
  eor x21, x5, x21, ror #56
  bic x29, x21, x23, ror #38
  eor x1, x1, x22, ror #63
  ldr x26, [x3, #64]
  eor x29, x29, x25, ror #47
  bic x22, x23, x25, ror #9
  eor x6, x6, x28, ror #56
  bic x28, x30, x24, ror #41
  bic x20, x24, x21, ror #5
  eor x12, x12, x26, ror #36
  eor x16, x16, x29, ror #54
  eor x26, x20, x23, ror #43
  mul v29.8h, v20.8h, v19.8h
  ldr q6, [x14, #80]
  eor x23, x22, x30, ror #44
  stp x29, x26, [x3, #328]
  ldr x25, [x3, #16]
  mls v3.8h, v16.8h, v0.h[0]
  uzp1 v23.4s, v27.4s, v9.4s
  sub v21.8h, v23.8h, v3.8h
  eor x30, x28, x21, ror #46
  eor x6, x6, x26, ror #49
  eor x24, x27, x24, ror #12
  eor x20, x1, x24, ror #37
  ldr x21, [x3, #112]
  eor x19, x19, x23, ror #28
  ldr x22, [x3, #120]
  eor x7, x7, x22, ror #54
  eor x26, x13, x25, ror #50
  ldr q17, [x14, #96]
  add v20.8h, v23.8h, v3.8h
  eor x1, x17, x21, ror #58
  ldr x28, [x3, #168]
  eor x13, x5, x28, ror #23
  stp x30, x24, [x3, #344]
  bic x21, x1, x12, ror #48
  uzp1 v27.4s, v24.4s, v10.4s
  mls v29.8h, v4.8h, v0.h[0]
  sqrdmulh v22.8h, v21.8h, v1.8h
  bic x25, x7, x1, ror #2
  sub v26.8h, v27.8h, v29.8h
  sqrdmulh v9.8h, v20.8h, v6.8h
  bic x29, x13, x7, ror #25
  eor x17, x29, x1, ror #27
  mul v18.8h, v21.8h, v17.8h
  add v25.8h, v27.8h, v29.8h
  eor x27, x21, x26, ror #41
  eor x29, x11, x30, ror #8
  bic x24, x26, x13, ror #60
  eor x28, x25, x12, ror #50
  eor x5, x24, x7, ror #21
  ldr q30, [x14, #64]
  mul v30.8h, v20.8h, v30.8h
  eor x6, x6, x28, ror #23
  add x10, x10, #16
  mls v18.8h, v22.8h, v0.h[0]
  add v29.8h, v26.8h, v18.8h
  bic x30, x12, x26, ror #57
  eor x24, x30, x13, ror #53
  sub v21.8h, v26.8h, v18.8h
  stp x27, x28, [x3, #368]
  eor x1, x20, x5, ror #2
  str x24, [x3, #400]
  eor x16, x16, x27, ror #25
  mls v30.8h, v9.8h, v0.h[0]
  add v31.8h, v25.8h, v30.8h
  str x23, [x3, #360]
  sub v10.8h, v25.8h, v30.8h
  stp x17, x5, [x3, #384]
  eor x11, x29, x17, ror #62
  eor x19, x19, x24, ror #9
  stp q31, q29, [x0]
  stp q10, q21, [x0, #32]
  add x0, x0, #64
  subs x4, x4, #1
  b.ne Lfastpq_kem_row4_with_neon_loop
  ldp x19, x20, [sp, #0]
  ldp x21, x22, [sp, #16]
  ldp x23, x24, [sp, #32]
  ldp x25, x26, [sp, #48]
  ldp x27, x28, [sp, #64]
  ldp x29, x30, [sp, #80]
  ldp d8, d9, [sp, #96]
  ldp d10, d11, [sp, #112]
  add sp, sp, #128
  .cfi_def_cfa 31, 0
  .cfi_restore 19
  .cfi_restore 20
  .cfi_restore 21
  .cfi_restore 22
  .cfi_restore 23
  .cfi_restore 24
  .cfi_restore 25
  .cfi_restore 26
  .cfi_restore 27
  .cfi_restore 28
  .cfi_restore 29
  .cfi_restore 30
  .cfi_restore 72
  .cfi_restore 73
  .cfi_restore 74
  .cfi_restore 75
  ret
FASTP_END fastpq_kem_row4_with_neon

FASTP_TEXT fastpq_kem_middle_with_neon
/* The last three layers of the inverse NTT, in place. Interleaved with them, the last 8 rounds on the state at x1 + 208. From halfwords with |x| <= 23594 to halfwords with |x| <= 32438. */
  .p2align 6
FASTP_LOCAL fastpq_kem_middle_with_neon
  sub sp, sp, #96
  .cfi_def_cfa 31, 96
  stp x19, x20, [sp, #0]
  stp x21, x22, [sp, #16]
  stp x23, x24, [sp, #32]
  stp x25, x26, [sp, #48]
  stp x27, x28, [sp, #64]
  stp x29, x30, [sp, #80]
  .cfi_offset 19, -96
  .cfi_offset 20, -88
  .cfi_offset 21, -80
  .cfi_offset 22, -72
  .cfi_offset 23, -64
  .cfi_offset 24, -56
  .cfi_offset 25, -48
  .cfi_offset 26, -40
  .cfi_offset 27, -32
  .cfi_offset 28, -24
  .cfi_offset 29, -16
  .cfi_offset 30, -8
  ldr x20, [x1, #384]
  ldr x19, [x1, #224]
  ldr x3, [x1, #216]
  ror x8, x3, #43
  ldr x2, [x1, #392]
  ldr x28, [x1, #208]
  ldr x22, [x1, #352]
  ldr x21, [x1, #240]
  ldr x12, [x1, #232]
  ldr x15, [x1, #264]
  ldr x9, [x1, #248]
  ldr x7, [x1, #312]
  mov x14, x12
  ldr x17, [x1, #360]
  ror x13, x21, #20
  ldr x29, [x1, #368]
  mov x6, x28
  ldr x26, [x1, #256]
  ldr x25, [x1, #272]
  FASTP_ADR x5, Lkem_neon_rounds
  ldr x3, [x1, #296]
  ldr x16, [x1, #288]
  ldr x30, [x1, #280]
  eor x23, x14, x25, ror #36
  eor x24, x13, x30, ror #44
  eor x4, x8, x26, ror #19
  eor x4, x4, x3, ror #56
  ror x10, x19, #50
  eor x10, x10, x15, ror #3
  eor x11, x23, x7, ror #63
  ldr x3, [x1, #328]
  ldr x27, [x1, #344]
  add x5, x5, #128
  eor x6, x6, x9, ror #61
  eor x6, x6, x16, ror #39
  ldr x13, [x1, #336]
  eor x28, x6, x3, ror #54
  ldr x26, [x1, #400]
  ldr x16, [x1, #320]
  eor x8, x4, x13, ror #49
  ldr x25, [x1, #304]
  eor x6, x24, x16, ror #58
  eor x13, x6, x17, ror #28
  eor x4, x10, x25, ror #46
  eor x13, x13, x26, ror #9
  eor x19, x4, x27, ror #8
  eor x10, x19, x20, ror #62
  eor x9, x11, x22, ror #37
  ldr x7, [x1, #376]
  eor x8, x8, x7, ror #23
  eor x12, x9, x2, ror #2
  eor x6, x28, x29, ror #25
  FASTP_ADR x14, Lkem_neon_middle_with_factors
  mov x15, #4
  FASTP_ADR x22, Lkem_neon_middle_with
  ldr q0, [x22]
  .p2align 4
Lfastpq_kem_middle_with_neon_loop:
  eor x2, x8, x12, ror #63
  ldr x20, [x1, #336]
  ldr q20, [x14]
  ldr x26, [x1, #256]
  ldr x29, [x1, #288]
  ldr x7, [x1, #232]
  eor x16, x13, x8, ror #63
  eor x3, x10, x13, ror #63
  ldr x27, [x1, #352]
  ldr x24, [x1, #384]
  ldr x19, [x1, #280]
  ldr q17, [x0, #192]
  ldr x28, [x1, #208]
  eor x11, x16, x28
  eor x17, x6, x10, ror #63
  eor x4, x12, x6, ror #63
  ldr x22, [x1, #400]
  eor x30, x3, x27, ror #37
  eor x22, x4, x22, ror #9
  eor x21, x4, x19, ror #44
  ldr q25, [x0, #448]
  ldr q6, [x14, #16]
  eor x23, x2, x24, ror #62
  eor x13, x16, x29, ror #39
  sqrdmulh v3.8h, v25.8h, v6.8h
  eor x9, x3, x7
  ldr x28, [x5]
  mul v18.8h, v25.8h, v20.8h
  eor x25, x17, x20, ror #49
  bic x10, x9, x23, ror #31
  bic x20, x11, x22, ror #50
  ldr x7, [x1, #304]
  eor x6, x17, x26, ror #19
  mul v19.8h, v17.8h, v20.8h
  eor x29, x2, x7, ror #46
  bic x24, x25, x13, ror #42
  bic x19, x29, x6, ror #63
  bic x27, x30, x29, ror #42
  bic x26, x22, x30, ror #57
  ldr q16, [x14, #64]
  sqrdmulh v24.8h, v17.8h, v6.8h
  eor x19, x11, x19, ror #21
  eor x8, x20, x30, ror #43
  bic x12, x13, x21, ror #47
  eor x30, x27, x6, ror #41
  bic x7, x6, x11, ror #44
  ldr x6, [x1, #312]
  ldr q5, [x0, #320]
  ldr x11, [x1, #248]
  ldr q23, [x14, #32]
  eor x26, x26, x29, ror #35
  stp x26, x8, [x1, #16]
  bic x20, x23, x25, ror #16
  eor x13, x20, x13, ror #58
  eor x25, x10, x25, ror #47
  eor x27, x12, x9, ror #39
  bic x29, x21, x9, ror #56
  eor x23, x29, x23, ror #23
  eor x22, x7, x22, ror #30
  ldr x7, [x1, #368]
  eor x9, x24, x21, ror #25
  mls v18.8h, v3.8h, v0.h[0]
  eor x29, x19, x28
  mov x12, x8
  eor x28, x16, x7, ror #25
  ldr x19, [x1, #360]
  ldr q4, [x14, #48]
  ldr x10, [x1, #216]
  ror x26, x26, #50
  eor x12, x12, x25, ror #36
  ldr x8, [x1, #264]
  ror x24, x30, #43
  ldr q27, [x0]
  mul v31.8h, v5.8h, v20.8h
  ldr q28, [x0, #128]
  stp x13, x25, [x1, #56]
  ldr q1, [x0, #384]
  add v29.8h, v1.8h, v18.8h
  eor x20, x2, x8, ror #3
  eor x7, x17, x10, ror #43
  ldr x10, [x1, #272]
  sqrdmulh v17.8h, v5.8h, v6.8h
  sub v7.8h, v1.8h, v18.8h
  ldr q25, [x0, #64]
  stp x29, x30, [x1]
  eor x6, x3, x6, ror #63
  bic x8, x6, x20, ror #19
  eor x30, x26, x13, ror #3
  str x22, [x1, #32]
  eor x13, x8, x7, ror #24
  mls v19.8h, v24.8h, v0.h[0]
  ror x21, x22, #20
  mov x22, x29
  mul v20.8h, v25.8h, v20.8h
  stp x27, x9, [x1, #40]
  eor x21, x21, x23, ror #44
  eor x19, x4, x19, ror #28
  sub v21.8h, v28.8h, v19.8h
  ldr x29, [x1, #392]
  mls v31.8h, v17.8h, v0.h[0]
  bic x26, x7, x28, ror #47
  eor x25, x3, x29, ror #2
  eor x8, x24, x9, ror #19
  bic x29, x19, x6, ror #47
  eor x24, x29, x20, ror #2
  ldr x9, [x1, #296]
  eor x26, x26, x19, ror #57
  bic x7, x20, x7, ror #5
  eor x7, x7, x28, ror #52
  str x7, [x1, #112]
  eor x27, x22, x27, ror #61
  bic x28, x28, x19, ror #10
  eor x19, x3, x10, ror #36
  eor x10, x28, x6, ror #57
  str x23, [x1, #72]
  eor x12, x12, x26, ror #63
  stp x10, x26, [x1, #96]
  eor x6, x27, x13, ror #39
  mul v5.8h, v7.8h, v16.8h
  ldr x20, [x1, #224]
  eor x26, x2, x20, ror #50
  ldr x22, [x1, #344]
  eor x20, x16, x11, ror #61
  ldr x29, [x1, #240]
  ldr q26, [x14, #160]
  eor x22, x2, x22, ror #8
  eor x28, x8, x24, ror #56
  eor x27, x21, x7, ror #58
  ldr q2, [x14, #176]
  ldr q18, [x0, #256]
  sub v22.8h, v18.8h, v31.8h
  ldr x23, [x1, #328]
  ldr q3, [x14, #80]
  sqrdmulh v1.8h, v7.8h, v3.8h
  eor x29, x4, x29, ror #20
  bic x11, x20, x29, ror #9
  eor x9, x17, x9, ror #56
  mul v24.8h, v29.8h, v23.8h
  ldr x3, [x1, #376]
  eor x17, x17, x3, ror #23
  add v7.8h, v28.8h, v19.8h
  eor x30, x30, x10, ror #46
  add v30.8h, v18.8h, v31.8h
  ldr x7, [x1, #320]
  bic x2, x22, x9, ror #5
  mul v23.8h, v7.8h, v23.8h
  eor x3, x11, x25, ror #44
  eor x11, x2, x20, ror #43
  bic x21, x29, x25, ror #35
  sqrdmulh v6.8h, v25.8h, v6.8h
  stp x13, x24, [x1, #80]
  ldr x24, [x1, #48]
  bic x8, x25, x22, ror #41
  eor x2, x8, x9, ror #46
  bic x25, x19, x26, ror #57
  eor x21, x21, x22, ror #12
  stp x2, x21, [x1, #136]
  ldr q17, [x14, #128]
  eor x22, x16, x23, ror #54
  bic x10, x9, x20, ror #38
  eor x9, x4, x7, ror #58
  bic x4, x26, x17, ror #60
  bic x13, x9, x19, ror #48
  eor x20, x13, x26, ror #41
  bic x23, x22, x9, ror #2
  eor x8, x10, x29, ror #47
  eor x10, x23, x19, ror #50
  mul v18.8h, v21.8h, v16.8h
  ldr q16, [x14, #208]
  sqrdmulh v31.8h, v7.8h, v4.8h
  eor x16, x30, x2, ror #8
  ldr x30, [x5, #8]
  ldr x23, [x1, #80]
  eor x2, x27, x3, ror #28
  ldr x27, [x1, #144]
  stp x20, x10, [x1, #160]
  sqrdmulh v19.8h, v29.8h, v4.8h
  ldr q28, [x14, #192]
  bic x7, x17, x22, ror #25
  eor x7, x7, x9, ror #27
  mls v23.8h, v31.8h, v0.h[0]
  eor x29, x25, x17, ror #53
  ldr q7, [x14, #112]
  eor x26, x4, x22, ror #21
  stp x8, x11, [x1, #120]
  mls v5.8h, v1.8h, v0.h[0]
  eor x25, x12, x21, ror #37
  eor x13, x16, x7, ror #62
  sub v4.8h, v22.8h, v5.8h
  mls v24.8h, v19.8h, v0.h[0]
  eor x19, x25, x26, ror #2
  ldr x9, [x1, #24]
  eor x28, x28, x11, ror #49
  mul v25.8h, v4.8h, v28.8h
  ldr x22, [x1]
  stp x7, x26, [x1, #176]
  eor x12, x6, x8, ror #54
  sub v31.8h, v30.8h, v24.8h
  str x3, [x1, #152]
  sqrdmulh v1.8h, v31.8h, v2.8h
  add v29.8h, v30.8h, v24.8h
  eor x7, x2, x29, ror #9
  sqrdmulh v7.8h, v29.8h, v7.8h
  eor x28, x28, x10, ror #23
  eor x12, x12, x20, ror #25
  eor x17, x28, x19, ror #63
  eor x4, x12, x13, ror #63
  eor x3, x7, x28, ror #63
  sqrdmulh v30.8h, v21.8h, v3.8h
  ldr x26, [x1, #96]
  str x29, [x1, #192]
  eor x2, x19, x12, ror #63
  eor x29, x17, x26, ror #46
  ldr x12, [x1, #192]
  eor x16, x13, x7, ror #63
  eor x21, x3, x22
  eor x10, x4, x24, ror #19
  bic x24, x29, x10, ror #63
  bic x28, x10, x21, ror #44
  eor x25, x16, x27, ror #37
  eor x27, x3, x23, ror #39
  ldr q19, [x14, #144]
  mls v20.8h, v6.8h, v0.h[0]
  eor x20, x2, x12, ror #9
  eor x26, x16, x9
  bic x12, x20, x25, ror #57
  ldr x9, [x1, #128]
  ldr q24, [x14, #96]
  ldr x8, [x1, #176]
  eor x11, x4, x9, ror #49
  mul v28.8h, v29.8h, v24.8h
  eor x13, x17, x8, ror #62
  bic x22, x13, x11, ror #16
  mls v28.8h, v7.8h, v0.h[0]
  bic x7, x21, x20, ror #50
  eor x19, x21, x24, ror #21
  eor x8, x19, x30
  bic x21, x25, x29, ror #42
  eor x9, x21, x10, ror #41
  add x14, x14, #224
  ror x10, x9, #43
  eor x6, x28, x20, ror #30
  ldr x30, [x1, #72]
  eor x30, x2, x30, ror #44
  bic x24, x26, x13, ror #31
  add v2.8h, v27.8h, v20.8h
  eor x7, x7, x25, ror #43
  mov x21, x7
  eor x24, x24, x11, ror #47
  eor x21, x21, x24, ror #36
  eor x23, x12, x29, ror #35
  stp x23, x7, [x1, #224]
  bic x25, x30, x26, ror #56
  ror x29, x23, #50
  bic x19, x27, x30, ror #47
  mls v18.8h, v30.8h, v0.h[0]
  ror x20, x6, #20
  ldr x12, [x1, #104]
  ldr x7, [x1, #56]
  eor x28, x19, x26, ror #39
  add v30.8h, v22.8h, v5.8h
  eor x13, x25, x13, ror #23
  bic x23, x11, x27, ror #42
  eor x19, x22, x27, ror #58
  eor x22, x23, x30, ror #25
  ldr x25, [x1, #8]
  ldr x11, [x1, #160]
  str x13, [x1, #280]
  stp x19, x24, [x1, #264]
  stp x8, x9, [x1, #208]
  eor x30, x10, x22, ror #19
  eor x9, x17, x7, ror #3
  eor x27, x4, x25, ror #43
  sqrdmulh v3.8h, v4.8h, v16.8h
  eor x10, x29, x19, ror #3
  eor x29, x16, x12, ror #63
  eor x11, x3, x11, ror #25
  ldr x25, [x1, #88]
  eor x13, x20, x13, ror #44
  sub v7.8h, v2.8h, v23.8h
  str x6, [x1, #240]
  mov x6, x8
  bic x23, x29, x9, ror #19
  ldr x8, [x1, #136]
  eor x23, x23, x27, ror #24
  ldr x26, [x1, #152]
  eor x12, x2, x26, ror #28
  ldr x19, [x1, #184]
  eor x6, x6, x28, ror #61
  sqrdmulh v19.8h, v30.8h, v19.8h
  stp x28, x22, [x1, #248]
  mul v24.8h, v30.8h, v17.8h
  bic x24, x12, x29, ror #47
  bic x28, x9, x27, ror #5
  eor x24, x24, x9, ror #2
  bic x7, x27, x11, ror #47
  sub v21.8h, v27.8h, v20.8h
  sub v27.8h, v21.8h, v18.8h
  eor x9, x7, x12, ror #57
  mls v24.8h, v19.8h, v0.h[0]
  bic x7, x11, x12, ror #10
  eor x26, x28, x11, ror #52
  eor x20, x30, x24, ror #56
  eor x11, x13, x26, ror #58
  eor x12, x21, x9, ror #63
  add v18.8h, v21.8h, v18.8h
  eor x21, x7, x29, ror #57
  ldr x29, [x1, #120]
  ldr x13, [x1, #16]
  ldr x22, [x1, #32]
  ldr x7, [x1, #64]
  str x26, [x1, #320]
  ldr x30, [x1, #112]
  eor x27, x16, x19, ror #2
  add v19.8h, v2.8h, v23.8h
  ldr x28, [x1, #40]
  eor x26, x3, x28, ror #61
  eor x29, x3, x29, ror #54
  mls v25.8h, v3.8h, v0.h[0]
  stp x21, x9, [x1, #304]
  eor x7, x16, x7, ror #36
  eor x9, x17, x8, ror #8
  sub v30.8h, v18.8h, v24.8h
  add v16.8h, v27.8h, v25.8h
  ldr x16, [x1, #168]
  eor x8, x2, x22, ror #20
  sub v20.8h, v19.8h, v28.8h
  eor x19, x17, x13, ror #50
  mul v29.8h, v31.8h, v26.8h
  eor x22, x4, x25, ror #56
  bic x17, x9, x22, ror #5
  eor x25, x17, x26, ror #43
  str q20, [x0, #256]
  str q30, [x0, #320]
  stp x23, x24, [x1, #288]
  eor x24, x20, x25, ror #49
  sub v6.8h, v27.8h, v25.8h
  bic x28, x8, x27, ror #35
  mls v29.8h, v1.8h, v0.h[0]
  bic x3, x26, x8, ror #9
  eor x17, x4, x16, ror #23
  bic x13, x17, x29, ror #25
  bic x16, x22, x26, ror #38
  eor x8, x16, x8, ror #47
  eor x16, x2, x30, ror #58
  bic x26, x7, x19, ror #57
  bic x4, x29, x16, ror #2
  stp x8, x25, [x1, #328]
  str q6, [x0, #448]
  eor x6, x6, x23, ror #39
  eor x3, x3, x27, ror #44
  str x3, [x1, #360]
  bic x20, x16, x7, ror #48
  eor x25, x26, x17, ror #53
  sub v2.8h, v7.8h, v29.8h
  add v21.8h, v18.8h, v24.8h
  str q2, [x0, #384]
  str q21, [x0, #64]
  eor x2, x4, x7, ror #50
  bic x26, x19, x17, ror #60
  eor x7, x28, x9, ror #12
  str x25, [x1, #400]
  bic x23, x27, x9, ror #41
  eor x30, x20, x19, ror #41
  stp x30, x2, [x1, #368]
  eor x10, x10, x21, ror #46
  eor x20, x23, x22, ror #46
  add v22.8h, v7.8h, v29.8h
  stp x20, x7, [x1, #344]
  add v4.8h, v19.8h, v28.8h
  str q4, [x0]
  str q22, [x0, #128]
  str q16, [x0, #192]
  eor x26, x26, x29, ror #21
  add x0, x0, #16
  eor x17, x13, x16, ror #27
  eor x3, x11, x3, ror #28
  eor x23, x6, x8, ror #54
  eor x6, x23, x30, ror #25
  eor x28, x10, x20, ror #8
  add x5, x5, #16
  eor x13, x3, x25, ror #9
  eor x19, x12, x7, ror #37
  eor x8, x24, x2, ror #23
  eor x12, x19, x26, ror #2
  stp x17, x26, [x1, #384]
  eor x10, x28, x17, ror #62
  subs x15, x15, #1
  b.ne Lfastpq_kem_middle_with_neon_loop
  ldr x25, [x1, #216]
  ldr x21, [x1, #328]
  ldr x30, [x1, #256]
  ror x15, x25, #43
  str x15, [x1, #216]
  ldr x6, [x1, #344]
  ldr x23, [x1, #352]
  ldr x27, [x1, #312]
  ldr x11, [x1, #248]
  ldr x20, [x1, #280]
  ror x26, x27, #63
  ldr x24, [x1, #400]
  ldr x2, [x1, #272]
  ldr x13, [x1, #336]
  ror x16, x11, #61
  ldr x10, [x1, #240]
  ror x27, x20, #44
  ldr x7, [x1, #224]
  ror x4, x7, #50
  ldr x25, [x1, #320]
  ldr x14, [x1, #288]
  ldr x7, [x1, #296]
  ldr x9, [x1, #304]
  ror x29, x2, #36
  str x4, [x1, #224]
  ror x12, x7, #56
  str x12, [x1, #296]
  ldr x15, [x1, #264]
  ror x0, x15, #3
  ror x4, x30, #19
  str x4, [x1, #256]
  ror x2, x10, #20
  str x27, [x1, #280]
  ror x6, x6, #8
  ldr x22, [x1, #360]
  ldr x30, [x1, #368]
  ldr x28, [x1, #392]
  ror x20, x13, #49
  str x20, [x1, #336]
  ror x7, x9, #46
  str x7, [x1, #304]
  str x2, [x1, #240]
  ror x19, x21, #54
  str x0, [x1, #264]
  ror x25, x25, #58
  str x19, [x1, #328]
  ror x12, x22, #28
  str x12, [x1, #360]
  ror x7, x30, #25
  str x7, [x1, #368]
  str x6, [x1, #344]
  ror x23, x23, #37
  str x23, [x1, #352]
  str x29, [x1, #272]
  ldr x21, [x1, #376]
  str x26, [x1, #312]
  ldr x5, [x1, #384]
  ror x22, x14, #39
  ror x8, x21, #23
  ror x9, x5, #62
  str x22, [x1, #288]
  str x25, [x1, #320]
  ror x29, x28, #2
  str x29, [x1, #392]
  ror x3, x24, #9
  str x3, [x1, #400]
  str x9, [x1, #384]
  str x16, [x1, #248]
  str x8, [x1, #376]
  ldp x19, x20, [sp, #0]
  ldp x21, x22, [sp, #16]
  ldp x23, x24, [sp, #32]
  ldp x25, x26, [sp, #48]
  ldp x27, x28, [sp, #64]
  ldp x29, x30, [sp, #80]
  add sp, sp, #96
  .cfi_def_cfa 31, 0
  .cfi_restore 19
  .cfi_restore 20
  .cfi_restore 21
  .cfi_restore 22
  .cfi_restore 23
  .cfi_restore 24
  .cfi_restore 25
  .cfi_restore 26
  .cfi_restore 27
  .cfi_restore 28
  .cfi_restore 29
  .cfi_restore 30
  ret
FASTP_END fastpq_kem_middle_with_neon

FASTP_TEXT fastpq_kem_finish_u10_neon
/* The twist of the inverse NTT, the addition of noise, Compress and ByteEncode, from halfwords with |x| <= 32438. */
  .p2align 6
FASTP_LOCAL fastpq_kem_finish_u10_neon
  sub sp, sp, #64
  .cfi_def_cfa 31, 64
  stp d8, d9, [sp, #0]
  stp d10, d11, [sp, #16]
  stp d12, d13, [sp, #32]
  stp d14, d15, [sp, #48]
  .cfi_offset 72, -64
  .cfi_offset 73, -56
  .cfi_offset 74, -48
  .cfi_offset 75, -40
  .cfi_offset 76, -32
  .cfi_offset 77, -24
  .cfi_offset 78, -16
  .cfi_offset 79, -8
  ldr q1, [x2]
  FASTP_ADR x13, Lkem_neon_finish_u10
  ldr q5, [x13, #16]
  ushr v21.16b, v1.16b, #4
  ldr q6, [x13]
  and v19.16b, v1.16b, v5.16b
  FASTP_ADR x4, Lkem_neon_finish_u10_factors
  ldr q30, [x13, #112]
  ldr q7, [x4, #80]
  ldr q16, [x13, #32]
  ldp q14, q26, [x1]
  ldr q24, [x13, #64]
  ldr q23, [x4, #48]
  tbl v29.16b, {v6.16b}, v21.16b
  tbl v11.16b, {v6.16b}, v19.16b
  sqrdmulh v3.8h, v26.8h, v23.8h
  zip2 v8.16b, v11.16b, v29.16b
  zip1 v1.16b, v16.16b, v8.16b
  zip1 v13.16b, v11.16b, v29.16b
  ldr q10, [x4, #16]
  zip2 v19.16b, v16.16b, v8.16b
  mov x5, #7
  ldr q15, [x4]
  ldr q18, [x4, #32]
  ldp q17, q8, [x1, #32]
  zip1 v23.16b, v16.16b, v13.16b
  ldr q21, [x4, #112]
  zip2 v22.16b, v16.16b, v13.16b
  sqrdmulh v20.8h, v8.8h, v21.8h
  ldr q9, [x4, #64]
  ldr q0, [x13, #48]
  mla v1.8h, v17.8h, v9.8h
  sqrdmulh v31.8h, v17.8h, v7.8h
  sqrdmulh v7.8h, v14.8h, v10.8h
  mls v1.8h, v31.8h, v0.h[0]
  shl v27.8h, v1.8h, #8
  sub v21.8h, v24.8h, v1.8h
  sqdmulh v4.8h, v1.8h, v0.h[2]
  ldr q28, [x13, #80]
  mla v23.8h, v14.8h, v15.8h
  mls v23.8h, v7.8h, v0.h[0]
  ldr q29, [x13, #96]
  shl v11.8h, v23.8h, #8
  ldr q10, [x4, #96]
  mla v19.8h, v8.8h, v10.8h
  mla v22.8h, v26.8h, v18.8h
  mls v22.8h, v3.8h, v0.h[0]
  sqdmulh v26.8h, v22.8h, v0.h[2]
  sub v1.8h, v24.8h, v23.8h
  mls v19.8h, v20.8h, v0.h[0]
  ldr q7, [x13, #128]
  sub v3.8h, v24.8h, v22.8h
  sqdmulh v2.8h, v23.8h, v0.h[2]
  shl v18.8h, v22.8h, #8
  add v23.8h, v1.8h, v11.8h
  .p2align 4
Lfastpq_kem_finish_u10_neon_loop:
  ldr q31, [x4, #176]
  ldr q22, [x2, #16]
  ldp q17, q8, [x1, #96]
  ushr v11.16b, v22.16b, #4
  tbl v12.16b, {v6.16b}, v11.16b
  sub v15.8h, v24.8h, v19.8h
  and v22.16b, v22.16b, v5.16b
  sqdmulh v20.8h, v19.8h, v0.h[2]
  tbl v10.16b, {v6.16b}, v22.16b
  ldr q25, [x4, #144]
  ldr q11, [x4, #208]
  sqrdmulh v1.8h, v17.8h, v11.8h
  add v21.8h, v21.8h, v27.8h
  ldr q11, [x4, #240]
  sqrdmulh v11.8h, v8.8h, v11.8h
  zip1 v14.16b, v10.16b, v12.16b
  zip2 v12.16b, v10.16b, v12.16b
  shl v19.8h, v19.8h, #8
  zip1 v22.16b, v16.16b, v12.16b
  add v13.8h, v3.8h, v18.8h
  ssra v13.8h, v26.8h, #11
  ushl v9.8h, v13.8h, v28.8h
  ldp q13, q26, [x1, #64]
  sqrdmulh v3.8h, v13.8h, v25.8h
  ssra v23.8h, v2.8h, #11
  add v25.8h, v15.8h, v19.8h
  zip1 v18.16b, v16.16b, v14.16b
  ldr q19, [x4, #128]
  mla v18.8h, v13.8h, v19.8h
  ldr q19, [x4, #192]
  mla v22.8h, v17.8h, v19.8h
  mls v18.8h, v3.8h, v0.h[0]
  ldr q10, [x4, #160]
  ushl v19.8h, v23.8h, v28.8h
  ssra v21.8h, v4.8h, #11
  ushl v4.4s, v9.4s, v29.4s
  ssra v25.8h, v20.8h, #11
  add x1, x1, #64
  ushl v17.4s, v19.4s, v29.4s
  ushr v13.2d, v4.2d, #12
  sqrdmulh v20.8h, v26.8h, v31.8h
  ldr q3, [x4, #224]
  zip2 v19.16b, v16.16b, v12.16b
  ushr v12.2d, v17.2d, #12
  sqdmulh v2.8h, v18.8h, v0.h[2]
  mls v22.8h, v1.8h, v0.h[0]
  mla v19.8h, v8.8h, v3.8h
  mls v19.8h, v11.8h, v0.h[0]
  ushl v9.8h, v21.8h, v28.8h
  ushl v8.4s, v9.4s, v29.4s
  zip2 v11.16b, v16.16b, v14.16b
  mla v11.8h, v26.8h, v10.8h
  ushl v4.8h, v25.8h, v28.8h
  shl v27.8h, v22.8h, #8
  ushl v4.4s, v4.4s, v29.4s
  shl v31.8h, v18.8h, #8
  sub v9.8h, v24.8h, v18.8h
  ushr v14.2d, v8.2d, #12
  sub v21.8h, v24.8h, v22.8h
  mls v11.8h, v20.8h, v0.h[0]
  shl v18.8h, v11.8h, #8
  sub v3.8h, v24.8h, v11.8h
  add x2, x2, #16
  tbl v8.16b, {v12.16b, v13.16b}, v30.16b
  sqdmulh v26.8h, v11.8h, v0.h[2]
  add v23.8h, v9.8h, v31.8h
  stur q8, [x0]
  ushr v15.2d, v4.2d, #12
  add x4, x4, #128
  sqdmulh v4.8h, v22.8h, v0.h[2]
  tbl v1.16b, {v14.16b, v15.16b}, v7.16b
  tbl v12.16b, {v13.16b, v14.16b}, v7.16b
  stur q12, [x0, #14]
  stur q1, [x0, #24]
  add x0, x0, #40
  subs x5, x5, #1
  b.ne Lfastpq_kem_finish_u10_neon_loop
  ssra v23.8h, v2.8h, #11
  sqdmulh v5.8h, v19.8h, v0.h[2]
  add v17.8h, v3.8h, v18.8h
  ssra v17.8h, v26.8h, #11
  shl v8.8h, v19.8h, #8
  sub v24.8h, v24.8h, v19.8h
  add v16.8h, v24.8h, v8.8h
  ushl v10.8h, v23.8h, v28.8h
  ushl v23.4s, v10.4s, v29.4s
  ssra v16.8h, v5.8h, #11
  add v8.8h, v21.8h, v27.8h
  ushl v24.8h, v16.8h, v28.8h
  ssra v8.8h, v4.8h, #11
  ushl v21.4s, v24.4s, v29.4s
  ushl v4.8h, v8.8h, v28.8h
  ushl v14.4s, v4.4s, v29.4s
  ushl v15.8h, v17.8h, v28.8h
  ushr v27.2d, v14.2d, #12
  ushl v0.4s, v15.4s, v29.4s
  ushr v28.2d, v21.2d, #12
  ushr v26.2d, v0.2d, #12
  tbl v19.16b, {v26.16b, v27.16b}, v7.16b
  ushr v25.2d, v23.2d, #12
  tbl v14.16b, {v27.16b, v28.16b}, v7.16b
  tbl v8.16b, {v25.16b, v26.16b}, v30.16b
  stur q8, [x0]
  stur q19, [x0, #14]
  stur q14, [x0, #24]
  ldp d8, d9, [sp, #0]
  ldp d10, d11, [sp, #16]
  ldp d12, d13, [sp, #32]
  ldp d14, d15, [sp, #48]
  add sp, sp, #64
  .cfi_def_cfa 31, 0
  .cfi_restore 72
  .cfi_restore 73
  .cfi_restore 74
  .cfi_restore 75
  .cfi_restore 76
  .cfi_restore 77
  .cfi_restore 78
  .cfi_restore 79
  ret
FASTP_END fastpq_kem_finish_u10_neon

FASTP_TEXT fastpq_kem_finish_u11_neon
/* The twist of the inverse NTT, the addition of noise, Compress and ByteEncode, from halfwords with |x| <= 32438. */
  .p2align 6
FASTP_LOCAL fastpq_kem_finish_u11_neon
  sub sp, sp, #64
  .cfi_def_cfa 31, 64
  stp d8, d9, [sp, #0]
  stp d10, d11, [sp, #16]
  stp d12, d13, [sp, #32]
  stp d14, d15, [sp, #48]
  .cfi_offset 72, -64
  .cfi_offset 73, -56
  .cfi_offset 74, -48
  .cfi_offset 75, -40
  .cfi_offset 76, -32
  .cfi_offset 77, -24
  .cfi_offset 78, -16
  .cfi_offset 79, -8
  FASTP_ADR x3, Lkem_neon_finish_u11
  ldr q3, [x3, #48]
  ldr q0, [x3]
  FASTP_ADR x4, Lkem_neon_finish_u11_factors
  ldr q28, [x4]
  ldr q27, [x2]
  ldp q13, q29, [x1, #32]
  ldr q1, [x3, #16]
  mov x5, #7
  and v8.16b, v27.16b, v1.16b
  ldp q21, q9, [x1]
  ldr q6, [x4, #112]
  ushr v2.16b, v27.16b, #4
  ldr q31, [x4, #16]
  tbl v30.16b, {v0.16b}, v2.16b
  tbl v19.16b, {v0.16b}, v8.16b
  ldr q14, [x4, #32]
  ldr q26, [x4, #48]
  sqrdmulh v23.8h, v9.8h, v26.8h
  sqrdmulh v18.8h, v21.8h, v31.8h
  ldr q20, [x4, #80]
  sqrdmulh v24.8h, v13.8h, v20.8h
  ldr q2, [x3, #32]
  sqrdmulh v27.8h, v29.8h, v6.8h
  ldr q16, [x3, #128]
  ldr q7, [x3, #112]
  zip2 v26.16b, v19.16b, v30.16b
  zip2 v6.16b, v2.16b, v26.16b
  zip1 v25.16b, v2.16b, v26.16b
  zip1 v15.16b, v19.16b, v30.16b
  zip1 v10.16b, v2.16b, v15.16b
  ldr q4, [x3, #64]
  zip2 v17.16b, v2.16b, v15.16b
  mla v17.8h, v9.8h, v14.8h
  ldr q5, [x3, #80]
  ldr q12, [x4, #64]
  mla v25.8h, v13.8h, v12.8h
  mls v25.8h, v24.8h, v3.h[0]
  sub v20.8h, v4.8h, v25.8h
  mls v17.8h, v23.8h, v3.h[0]
  mla v10.8h, v21.8h, v28.8h
  mls v10.8h, v18.8h, v3.h[0]
  sqdmulh v19.8h, v10.8h, v3.h[2]
  sub v18.8h, v4.8h, v10.8h
  ldr q11, [x4, #96]
  mla v6.8h, v29.8h, v11.8h
  mls v6.8h, v27.8h, v3.h[0]
  sqdmulh v28.8h, v6.8h, v3.h[2]
  mla v18.8h, v10.8h, v3.h[4]
  sub v31.8h, v4.8h, v17.8h
  mla v31.8h, v17.8h, v3.h[4]
  sub v22.8h, v4.8h, v6.8h
  mla v20.8h, v25.8h, v3.h[4]
  sqdmulh v11.8h, v17.8h, v3.h[2]
  ssra v31.8h, v11.8h, #11
  mla v22.8h, v6.8h, v3.h[4]
  sqdmulh v21.8h, v25.8h, v3.h[2]
  ldr q6, [x3, #96]
  ssra v18.8h, v19.8h, #11
  .p2align 4
Lfastpq_kem_finish_u11_neon_loop:
  ldr q17, [x2, #16]
  ldr q11, [x4, #192]
  and v30.16b, v17.16b, v1.16b
  tbl v24.16b, {v0.16b}, v30.16b
  ushr v8.16b, v17.16b, #4
  tbl v25.16b, {v0.16b}, v8.16b
  add x2, x2, #16
  ldp q8, q10, [x1, #64]
  zip1 v9.16b, v24.16b, v25.16b
  ldr q15, [x4, #176]
  ushl v29.8h, v31.8h, v5.8h
  ushl v14.4s, v29.4s, v6.4s
  zip2 v27.16b, v24.16b, v25.16b
  zip2 v19.16b, v2.16b, v27.16b
  zip1 v29.16b, v2.16b, v9.16b
  ldr q12, [x4, #208]
  ldr q31, [x4, #240]
  ldp q17, q13, [x1, #96]
  ldr q26, [x4, #224]
  add x1, x1, #64
  ushl v23.8h, v18.8h, v5.8h
  ssra v22.8h, v28.8h, #11
  ssra v20.8h, v21.8h, #11
  mla v19.8h, v13.8h, v26.8h
  sqrdmulh v25.8h, v13.8h, v31.8h
  ushl v24.4s, v23.4s, v6.4s
  mls v19.8h, v25.8h, v3.h[0]
  ldr q31, [x4, #144]
  ushl v13.8h, v20.8h, v5.8h
  sqrdmulh v31.8h, v8.8h, v31.8h
  ushl v25.8h, v22.8h, v5.8h
  zip1 v26.2d, v24.2d, v14.2d
  zip2 v30.16b, v2.16b, v9.16b
  zip2 v24.2d, v24.2d, v14.2d
  sqrdmulh v14.8h, v10.8h, v15.8h
  sqrdmulh v22.8h, v17.8h, v12.8h
  shl v28.2d, v26.2d, #10
  zip1 v15.16b, v2.16b, v27.16b
  ldr q9, [x4, #128]
  ushl v18.4s, v13.4s, v6.4s
  ldr q23, [x4, #160]
  mla v30.8h, v10.8h, v23.8h
  mla v29.8h, v8.8h, v9.8h
  mls v29.8h, v31.8h, v3.h[0]
  add x4, x4, #128
  mla v15.8h, v17.8h, v11.8h
  ushl v13.4s, v25.4s, v6.4s
  zip2 v23.2d, v18.2d, v13.2d
  zip1 v9.2d, v18.2d, v13.2d
  mls v15.8h, v22.8h, v3.h[0]
  sub v22.8h, v4.8h, v19.8h
  sub v20.8h, v4.8h, v15.8h
  mls v30.8h, v14.8h, v3.h[0]
  shl v21.2d, v9.2d, #10
  ushr v14.2d, v23.2d, #30
  sub v31.8h, v4.8h, v30.8h
  shl v11.2d, v24.2d, #34
  ushr v12.2d, v24.2d, #30
  shl v13.2d, v23.2d, #34
  sub v18.8h, v4.8h, v29.8h
  sri v11.2d, v28.2d, #20
  mla v22.8h, v19.8h, v3.h[4]
  sri v13.2d, v21.2d, #20
  tbl v24.16b, {v13.16b, v14.16b}, v7.16b
  sqdmulh v28.8h, v19.8h, v3.h[2]
  sqdmulh v26.8h, v29.8h, v3.h[2]
  mla v20.8h, v15.8h, v3.h[4]
  tbl v17.16b, {v11.16b, v12.16b}, v7.16b
  mla v18.8h, v29.8h, v3.h[4]
  stur q24, [x0, #22]
  sqdmulh v21.8h, v15.8h, v3.h[2]
  stur q17, [x0]
  tbl v8.16b, {v11.16b, v12.16b}, v16.16b
  stur q8, [x0, #6]
  tbl v10.16b, {v13.16b, v14.16b}, v16.16b
  stur q10, [x0, #28]
  sqdmulh v14.8h, v30.8h, v3.h[2]
  mla v31.8h, v30.8h, v3.h[4]
  add x0, x0, #44
  ssra v31.8h, v14.8h, #11
  ssra v18.8h, v26.8h, #11
  subs x5, x5, #1
  b.ne Lfastpq_kem_finish_u11_neon_loop
  ushl v9.8h, v18.8h, v5.8h
  ssra v22.8h, v28.8h, #11
  ushl v8.8h, v31.8h, v5.8h
  ushl v0.4s, v8.4s, v6.4s
  ushl v4.8h, v22.8h, v5.8h
  ushl v23.4s, v4.4s, v6.4s
  ssra v20.8h, v21.8h, #11
  ushl v20.8h, v20.8h, v5.8h
  ushl v31.4s, v20.4s, v6.4s
  zip2 v19.2d, v31.2d, v23.2d
  zip1 v17.2d, v31.2d, v23.2d
  ushl v13.4s, v9.4s, v6.4s
  zip2 v21.2d, v13.2d, v0.2d
  shl v27.2d, v19.2d, #34
  ushr v26.2d, v21.2d, #30
  zip1 v18.2d, v13.2d, v0.2d
  shl v24.2d, v17.2d, #10
  sri v27.2d, v24.2d, #20
  ushr v28.2d, v19.2d, #30
  tbl v8.16b, {v27.16b, v28.16b}, v16.16b
  shl v31.2d, v18.2d, #10
  tbl v20.16b, {v27.16b, v28.16b}, v7.16b
  stur q20, [x0, #22]
  stur q8, [x0, #28]
  shl v25.2d, v21.2d, #34
  sri v25.2d, v31.2d, #20
  tbl v13.16b, {v25.16b, v26.16b}, v16.16b
  tbl v0.16b, {v25.16b, v26.16b}, v7.16b
  stur q0, [x0]
  stur q13, [x0, #6]
  ldp d8, d9, [sp, #0]
  ldp d10, d11, [sp, #16]
  ldp d12, d13, [sp, #32]
  ldp d14, d15, [sp, #48]
  add sp, sp, #64
  .cfi_def_cfa 31, 0
  .cfi_restore 72
  .cfi_restore 73
  .cfi_restore 74
  .cfi_restore 75
  .cfi_restore 76
  .cfi_restore 77
  .cfi_restore 78
  .cfi_restore 79
  ret
FASTP_END fastpq_kem_finish_u11_neon

FASTP_TEXT fastpq_kem_finish_v4_neon
/* The twist of the inverse NTT, the addition of noise and the message, Compress and ByteEncode, from halfwords with |x| <= 32438. */
  .p2align 6
FASTP_LOCAL fastpq_kem_finish_v4_neon
  FASTP_ADR x7, Lkem_neon_finish_v4
  mov x6, #8
  ldr q0, [x7]
  ldr q5, [x7, #80]
  ldr q1, [x7, #16]
  ldr q4, [x7, #64]
  ldr q7, [x7, #112]
  ldr q3, [x7, #48]
  FASTP_ADR x5, Lkem_neon_finish_v4_factors
  ldr q2, [x7, #32]
  ldr q6, [x7, #96]
  .p2align 4
Lfastpq_kem_finish_v4_neon_loop:
  ldr s21, [x3]
  ldr q16, [x2]
  ushr v17.16b, v16.16b, #4
  and v18.16b, v16.16b, v1.16b
  tbl v25.16b, {v21.16b}, v2.16b
  tbl v31.16b, {v0.16b}, v17.16b
  cmtst v22.16b, v25.16b, v3.16b
  tbl v16.16b, {v21.16b}, v6.16b
  ldr q27, [x5, #48]
  ldp q17, q19, [x1]
  tbl v24.16b, {v0.16b}, v18.16b
  ldr q28, [x5, #16]
  sqrdmulh v27.8h, v19.8h, v27.8h
  sqrdmulh v18.8h, v17.8h, v28.8h
  cmtst v26.16b, v16.16b, v3.16b
  ldr q20, [x5, #80]
  and v16.16b, v22.16b, v4.16b
  zip1 v25.16b, v24.16b, v31.16b
  add v21.16b, v25.16b, v16.16b
  ldp q23, q25, [x1, #32]
  saddw v16.8h, v5.8h, v21.8b
  sqrdmulh v29.8h, v23.8h, v20.8h
  and v22.16b, v26.16b, v4.16b
  ldr q30, [x5]
  zip2 v20.16b, v24.16b, v31.16b
  ldr q31, [x5, #112]
  sqrdmulh v31.8h, v25.8h, v31.8h
  mla v16.8h, v17.8h, v30.8h
  add v24.16b, v20.16b, v22.16b
  ldr q17, [x5, #64]
  ldr q26, [x5, #32]
  mls v16.8h, v18.8h, v7.h[0]
  neg v20.8h, v16.8h
  sqdmulh v18.8h, v16.8h, v7.h[2]
  saddw2 v28.8h, v5.8h, v21.16b
  mla v28.8h, v19.8h, v26.8h
  mls v28.8h, v27.8h, v7.h[0]
  saddw2 v16.8h, v5.8h, v24.16b
  saddw v22.8h, v5.8h, v24.8b
  mla v22.8h, v23.8h, v17.8h
  mls v22.8h, v29.8h, v7.h[0]
  neg v29.8h, v22.8h
  neg v17.8h, v28.8h
  ldr q26, [x5, #96]
  sqdmulh v23.8h, v28.8h, v7.h[2]
  mla v16.8h, v25.8h, v26.8h
  mls v16.8h, v31.8h, v7.h[0]
  neg v24.8h, v16.8h
  sqdmulh v28.8h, v22.8h, v7.h[2]
  sqdmulh v26.8h, v16.8h, v7.h[2]
  ssra v24.8h, v26.8h, #11
  add x5, x5, #128
  add x3, x3, #4
  ssra v29.8h, v28.8h, #11
  add x2, x2, #16
  ssra v20.8h, v18.8h, #11
  ssra v17.8h, v23.8h, #11
  uzp1 v20.16b, v20.16b, v17.16b
  uzp1 v19.16b, v29.16b, v24.16b
  uzp2 v28.16b, v20.16b, v19.16b
  uzp1 v24.16b, v20.16b, v19.16b
  sli v24.16b, v28.16b, #4
  add x1, x1, #64
  str q24, [x0]
  add x0, x0, #16
  subs x6, x6, #1
  b.ne Lfastpq_kem_finish_v4_neon_loop
  ret
FASTP_END fastpq_kem_finish_v4_neon

FASTP_TEXT fastpq_kem_finish_v5_neon
/* The twist of the inverse NTT, the addition of noise and the message, Compress and ByteEncode, from halfwords with |x| <= 32438. */
  .p2align 6
FASTP_LOCAL fastpq_kem_finish_v5_neon
  sub sp, sp, #64
  .cfi_def_cfa 31, 64
  stp d8, d9, [sp, #0]
  stp d10, d11, [sp, #16]
  stp d12, d13, [sp, #32]
  stp d14, d15, [sp, #48]
  .cfi_offset 72, -64
  .cfi_offset 73, -56
  .cfi_offset 74, -48
  .cfi_offset 75, -40
  .cfi_offset 76, -32
  .cfi_offset 77, -24
  .cfi_offset 78, -16
  .cfi_offset 79, -8
  mov x6, #8
  FASTP_ADR x9, Lkem_neon_finish_v5
  ldr q4, [x9, #64]
  ldr q5, [x9, #80]
  ldr q3, [x9, #48]
  ldr q0, [x9]
  ldr q16, [x9, #128]
  ldr q2, [x9, #32]
  ldr q17, [x9, #144]
  ldr q1, [x9, #16]
  ldr q20, [x9, #192]
  ldr q7, [x9, #112]
  ldr q19, [x9, #176]
  ldr q6, [x9, #96]
  ldr q18, [x9, #160]
  FASTP_ADR x5, Lkem_neon_finish_v5_factors
  .p2align 4
Lfastpq_kem_finish_v5_neon_loop:
  ldr q14, [x2]
  ldr s30, [x3]
  ldr q11, [x5]
  tbl v9.16b, {v30.16b}, v2.16b
  ldr q31, [x5, #48]
  ldr q24, [x5, #64]
  ushr v10.16b, v14.16b, #4
  cmtst v22.16b, v9.16b, v3.16b
  ldp q23, q15, [x1]
  and v21.16b, v14.16b, v1.16b
  tbl v9.16b, {v0.16b}, v21.16b
  tbl v27.16b, {v0.16b}, v10.16b
  ldp q29, q10, [x1, #32]
  tbl v28.16b, {v30.16b}, v6.16b
  sqrdmulh v21.8h, v15.8h, v31.8h
  zip1 v8.16b, v9.16b, v27.16b
  and v25.16b, v22.16b, v4.16b
  ldr q14, [x5, #80]
  sqrdmulh v13.8h, v29.8h, v14.8h
  cmtst v26.16b, v28.16b, v3.16b
  and v22.16b, v26.16b, v4.16b
  ldr q12, [x5, #16]
  add x2, x2, #16
  add x1, x1, #64
  sqrdmulh v12.8h, v23.8h, v12.8h
  add v26.16b, v8.16b, v25.16b
  ldr q28, [x5, #112]
  saddw2 v14.8h, v5.8h, v26.16b
  add x3, x3, #4
  zip2 v27.16b, v9.16b, v27.16b
  add v22.16b, v27.16b, v22.16b
  saddw v27.8h, v5.8h, v22.8b
  saddw2 v9.8h, v5.8h, v22.16b
  sqrdmulh v31.8h, v10.8h, v28.8h
  ldr q22, [x5, #32]
  saddw v30.8h, v5.8h, v26.8b
  mla v14.8h, v15.8h, v22.8h
  mls v14.8h, v21.8h, v7.h[0]
  mla v30.8h, v23.8h, v11.8h
  mls v30.8h, v12.8h, v7.h[0]
  sqdmulh v28.8h, v14.8h, v7.h[2]
  mla v27.8h, v29.8h, v24.8h
  neg v14.8h, v14.8h
  ssra v14.8h, v28.8h, #11
  sqdmulh v25.8h, v30.8h, v7.h[2]
  mls v27.8h, v13.8h, v7.h[0]
  neg v26.8h, v27.8h
  sqdmulh v28.8h, v27.8h, v7.h[2]
  ldr q12, [x5, #96]
  add x5, x5, #128
  mla v9.8h, v10.8h, v12.8h
  mls v9.8h, v31.8h, v7.h[0]
  neg v10.8h, v30.8h
  ssra v10.8h, v25.8h, #11
  sqdmulh v13.8h, v9.8h, v7.h[2]
  ssra v26.8h, v28.8h, #11
  uzp1 v14.16b, v10.16b, v14.16b
  ushl v24.16b, v14.16b, v16.16b
  ushl v24.8h, v24.8h, v17.8h
  neg v28.8h, v9.8h
  ssra v28.8h, v13.8h, #11
  uzp1 v13.16b, v26.16b, v28.16b
  ushl v9.16b, v13.16b, v16.16b
  ushl v13.8h, v9.8h, v17.8h
  ushl v14.4s, v13.4s, v18.4s
  ushl v15.4s, v24.4s, v18.4s
  ushr v30.2d, v15.2d, #12
  ushr v31.2d, v14.2d, #12
  tbl v25.16b, {v30.16b, v31.16b}, v19.16b
  stur q25, [x0]
  tbl v15.16b, {v30.16b, v31.16b}, v20.16b
  stur q15, [x0, #4]
  add x0, x0, #20
  subs x6, x6, #1
  b.ne Lfastpq_kem_finish_v5_neon_loop
  ldp d8, d9, [sp, #0]
  ldp d10, d11, [sp, #16]
  ldp d12, d13, [sp, #32]
  ldp d14, d15, [sp, #48]
  add sp, sp, #64
  .cfi_def_cfa 31, 0
  .cfi_restore 72
  .cfi_restore 73
  .cfi_restore 74
  .cfi_restore 75
  .cfi_restore 76
  .cfi_restore 77
  .cfi_restore 78
  .cfi_restore 79
  ret
FASTP_END fastpq_kem_finish_v5_neon

FASTP_TEXT fastpq_kem_finish_m4_neon
/* The twist of the inverse NTT, the addition of v, Compress and ByteEncode, from halfwords with |x| <= 32438. */
  .p2align 6
FASTP_LOCAL fastpq_kem_finish_m4_neon
  sub sp, sp, #16
  .cfi_def_cfa 31, 16
  stp d8, d9, [sp, #0]
  .cfi_offset 72, -16
  .cfi_offset 73, -8
  FASTP_ADR x17, Lkem_neon_finish_m4
  ldr q6, [x17, #96]
  ldr q17, [x17, #144]
  ldr q0, [x17]
  ldr q3, [x17, #48]
  ldr q1, [x17, #16]
  FASTP_ADR x4, Lkem_neon_finish_m4_factors
  ldr q7, [x17, #112]
  mov x5, #8
  ldr q2, [x17, #32]
  ldr q4, [x17, #64]
  ldr q16, [x17, #128]
  ldr q5, [x17, #80]
  .p2align 4
Lfastpq_kem_finish_m4_neon_loop:
  ldr q24, [x2]
  tbl v20.16b, {v24.16b}, v5.16b
  tbl v9.16b, {v24.16b}, v0.16b
  tbl v27.16b, {v24.16b}, v6.16b
  tbl v26.16b, {v24.16b}, v4.16b
  ldr q25, [x4, #80]
  ushl v21.8h, v9.8h, v1.8h
  ushl v18.8h, v20.8h, v1.8h
  ushl v24.8h, v27.8h, v1.8h
  and v29.16b, v21.16b, v2.16b
  and v30.16b, v18.16b, v2.16b
  sqrdmulh v23.8h, v29.8h, v3.h[0]
  ldp q19, q22, [x1, #32]
  ldp q31, q29, [x1]
  ushl v28.8h, v26.8h, v1.8h
  sqrdmulh v26.8h, v30.8h, v3.h[0]
  sqrdmulh v30.8h, v19.8h, v25.8h
  ldr q9, [x4, #112]
  and v18.16b, v24.16b, v2.16b
  sqrdmulh v20.8h, v18.8h, v3.h[0]
  ldr q27, [x4, #48]
  add v25.8h, v23.8h, v23.8h
  and v8.16b, v28.16b, v2.16b
  ldr q18, [x4, #16]
  sqrdmulh v28.8h, v31.8h, v18.8h
  ldr q23, [x4, #64]
  sqrdmulh v24.8h, v8.8h, v3.h[0]
  sqrdmulh v8.8h, v29.8h, v27.8h
  add v27.8h, v25.8h, v7.8h
  ldr q25, [x4]
  add v21.8h, v20.8h, v20.8h
  sqrdmulh v20.8h, v22.8h, v9.8h
  add v9.8h, v26.8h, v26.8h
  mla v27.8h, v31.8h, v25.8h
  add v18.8h, v9.8h, v7.8h
  add v24.8h, v24.8h, v24.8h
  mls v27.8h, v28.8h, v3.h[0]
  add x1, x1, #64
  mla v18.8h, v19.8h, v23.8h
  ldr q19, [x4, #96]
  mls v18.8h, v30.8h, v3.h[0]
  add v31.8h, v24.8h, v7.8h
  sqdmulh v28.8h, v27.8h, v3.h[2]
  ldr q26, [x4, #32]
  neg v30.8h, v27.8h
  mla v31.8h, v29.8h, v26.8h
  neg v25.8h, v18.8h
  mls v31.8h, v8.8h, v3.h[0]
  neg v26.8h, v31.8h
  add x2, x2, #16
  add x4, x4, #128
  sqdmulh v31.8h, v31.8h, v3.h[2]
  add v8.8h, v21.8h, v7.8h
  mla v8.8h, v22.8h, v19.8h
  ssra v26.8h, v31.8h, #11
  mls v8.8h, v20.8h, v3.h[0]
  neg v29.8h, v8.8h
  sqdmulh v19.8h, v18.8h, v3.h[2]
  ssra v30.8h, v28.8h, #11
  uzp1 v28.16b, v30.16b, v26.16b
  ssra v25.8h, v19.8h, #11
  sqdmulh v9.8h, v8.8h, v3.h[2]
  ssra v29.8h, v9.8h, #11
  uzp1 v19.16b, v25.16b, v29.16b
  cmtst v26.16b, v28.16b, v16.16b
  and v26.16b, v26.16b, v17.16b
  cmtst v27.16b, v19.16b, v16.16b
  and v31.16b, v27.16b, v17.16b
  addp v21.16b, v26.16b, v31.16b
  addp v26.16b, v21.16b, v21.16b
  addp v31.16b, v26.16b, v26.16b
  str s31, [x0]
  add x0, x0, #4
  subs x5, x5, #1
  b.ne Lfastpq_kem_finish_m4_neon_loop
  ldp d8, d9, [sp, #0]
  add sp, sp, #16
  .cfi_def_cfa 31, 0
  .cfi_restore 72
  .cfi_restore 73
  ret
FASTP_END fastpq_kem_finish_m4_neon

FASTP_TEXT fastpq_kem_finish_m5_neon
/* The twist of the inverse NTT, the addition of v, Compress and ByteEncode, from halfwords with |x| <= 32438. */
  .p2align 6
FASTP_LOCAL fastpq_kem_finish_m5_neon
  sub sp, sp, #16
  .cfi_def_cfa 31, 16
  stp d8, d9, [sp, #0]
  .cfi_offset 72, -16
  .cfi_offset 73, -8
  FASTP_ADR x9, Lkem_neon_finish_m5
  ldr q0, [x9]
  ldr q5, [x9, #80]
  ldr q6, [x9, #96]
  ldr q7, [x9, #112]
  ldr q2, [x9, #32]
  ldr q16, [x9, #128]
  mov x5, #8
  ldr q4, [x9, #64]
  ldr q17, [x9, #144]
  ldr q1, [x9, #16]
  ldr q3, [x9, #48]
  FASTP_ADR x4, Lkem_neon_finish_m5_factors
  .p2align 4
Lfastpq_kem_finish_m5_neon_loop:
  ldur q22, [x2]
  ldur q23, [x2, #4]
  tbl v29.16b, {v22.16b}, v0.16b
  ldr q18, [x4, #64]
  tbl v27.16b, {v22.16b}, v4.16b
  ushl v28.8h, v29.8h, v1.8h
  and v24.16b, v28.16b, v2.16b
  ldr q22, [x4, #16]
  tbl v29.16b, {v23.16b}, v5.16b
  tbl v21.16b, {v23.16b}, v6.16b
  sqrdmulh v20.8h, v24.8h, v3.h[0]
  ushl v27.8h, v27.8h, v1.8h
  and v26.16b, v27.16b, v2.16b
  ldp q28, q9, [x1]
  ushl v19.8h, v29.8h, v1.8h
  ushl v25.8h, v21.8h, v1.8h
  sqrdmulh v24.8h, v26.8h, v3.h[0]
  ldr q30, [x4, #48]
  sqrdmulh v23.8h, v28.8h, v22.8h
  and v21.16b, v25.16b, v2.16b
  sqrdmulh v26.8h, v21.8h, v3.h[0]
  and v22.16b, v19.16b, v2.16b
  sqrdmulh v31.8h, v22.8h, v3.h[0]
  ldr q25, [x4, #112]
  ldr q29, [x4, #32]
  ldp q21, q27, [x1, #32]
  sqrdmulh v25.8h, v27.8h, v25.8h
  add v20.8h, v20.8h, v20.8h
  sqrdmulh v30.8h, v9.8h, v30.8h
  ldr q8, [x4]
  add v19.8h, v20.8h, v7.8h
  mla v19.8h, v28.8h, v8.8h
  mls v19.8h, v23.8h, v3.h[0]
  add v20.8h, v31.8h, v31.8h
  add v23.8h, v24.8h, v24.8h
  add v24.8h, v23.8h, v7.8h
  mla v24.8h, v9.8h, v29.8h
  sqdmulh v9.8h, v19.8h, v3.h[2]
  add v8.8h, v20.8h, v7.8h
  ldr q23, [x4, #80]
  mls v24.8h, v30.8h, v3.h[0]
  neg v22.8h, v24.8h
  sqdmulh v20.8h, v24.8h, v3.h[2]
  neg v29.8h, v19.8h
  ldr q28, [x4, #96]
  sqrdmulh v19.8h, v21.8h, v23.8h
  mla v8.8h, v21.8h, v18.8h
  add v18.8h, v26.8h, v26.8h
  add v31.8h, v18.8h, v7.8h
  ssra v22.8h, v20.8h, #11
  mls v8.8h, v19.8h, v3.h[0]
  mla v31.8h, v27.8h, v28.8h
  ssra v29.8h, v9.8h, #11
  uzp1 v30.16b, v29.16b, v22.16b
  add x4, x4, #128
  mls v31.8h, v25.8h, v3.h[0]
  neg v9.8h, v8.8h
  sqdmulh v18.8h, v31.8h, v3.h[2]
  add x2, x2, #20
  cmtst v30.16b, v30.16b, v16.16b
  neg v19.8h, v31.8h
  ssra v19.8h, v18.8h, #11
  add x1, x1, #64
  and v20.16b, v30.16b, v17.16b
  sqdmulh v23.8h, v8.8h, v3.h[2]
  ssra v9.8h, v23.8h, #11
  uzp1 v9.16b, v9.16b, v19.16b
  cmtst v29.16b, v9.16b, v16.16b
  and v25.16b, v29.16b, v17.16b
  addp v8.16b, v20.16b, v25.16b
  addp v20.16b, v8.16b, v8.16b
  addp v21.16b, v20.16b, v20.16b
  str s21, [x0]
  add x0, x0, #4
  subs x5, x5, #1
  b.ne Lfastpq_kem_finish_m5_neon_loop
  ldp d8, d9, [sp, #0]
  add sp, sp, #16
  .cfi_def_cfa 31, 0
  .cfi_restore 72
  .cfi_restore 73
  ret
FASTP_END fastpq_kem_finish_m5_neon

FASTP_TEXT fastpq_kem_key_row2_neon
/* ByteEncode12 of a column of 2 products and noise, for 0 <= a < q, and e and the factors with |x| <= 17600. */
  .p2align 6
FASTP_LOCAL fastpq_kem_key_row2_neon
  sub sp, sp, #64
  .cfi_def_cfa 31, 64
  stp d8, d9, [sp, #0]
  stp d10, d11, [sp, #16]
  stp d12, d13, [sp, #32]
  stp d14, d15, [sp, #48]
  .cfi_offset 72, -64
  .cfi_offset 73, -56
  .cfi_offset 74, -48
  .cfi_offset 75, -40
  .cfi_offset 76, -32
  .cfi_offset 77, -24
  .cfi_offset 78, -16
  .cfi_offset 79, -8
  ldp q20, q19, [x3, #32]
  ldp q25, q18, [x3]
  uzp2 v4.8h, v25.8h, v18.8h
  uzp2 v26.8h, v20.8h, v19.8h
  sxtl2 v17.4s, v26.8h
  uzp1 v30.8h, v25.8h, v18.8h
  add x5, x2, #1024
  ldp q21, q13, [x5, #-992]
  add x4, x1, #0
  ldp q0, q12, [x4, #32]
  ldp q22, q15, [x5, #32]
  mov x8, #7
  add x7, x4, #1152
  uzp1 v3.8h, v20.8h, v19.8h
  sxtl v1.4s, v3.4h
  ldp q29, q8, [x4]
  ldp q14, q24, [x5, #-1024]
  ldp q18, q7, [x5, #64]
  ldp q31, q27, [x5, #-960]
  uzp1 v25.8h, v0.8h, v12.8h
  smlal2 v17.4s, v25.8h, v13.8h
  sxtl v11.4s, v26.4h
  smlal v1.4s, v25.4h, v21.4h
  smlal v11.4s, v25.4h, v13.4h
  uzp2 v10.8h, v0.8h, v12.8h
  FASTP_ADR x16, Lkem_neon_key_row2
  smlal v11.4s, v10.4h, v21.4h
  ldr q0, [x16]
  sxtl v2.4s, v4.4h
  uzp1 v23.8h, v29.8h, v8.8h
  sxtl2 v19.4s, v3.8h
  ldp q20, q9, [x7, #32]
  sxtl2 v5.4s, v4.8h
  smlal2 v19.4s, v25.8h, v21.8h
  sxtl2 v28.4s, v30.8h
  smlal2 v19.4s, v10.8h, v27.8h
  smlal v2.4s, v23.4h, v24.4h
  uzp2 v26.8h, v29.8h, v8.8h
  ldp q29, q3, [x7]
  smlal2 v28.4s, v23.8h, v14.8h
  smlal2 v5.4s, v23.8h, v24.8h
  ldr q6, [x16, #48]
  ldr q4, [x16, #32]
  uzp2 v12.8h, v20.8h, v9.8h
  uzp1 v13.8h, v20.8h, v9.8h
  smlal2 v5.4s, v26.8h, v14.8h
  ldr q16, [x16, #16]
  smlal v1.4s, v10.4h, v27.4h
  sxtl v27.4s, v30.4h
  uzp1 v30.8h, v29.8h, v3.8h
  ldp q9, q25, [x5]
  smlal v1.4s, v13.4h, v22.4h
  smlal v1.4s, v12.4h, v7.4h
  smlal v27.4s, v23.4h, v14.4h
  smlal v11.4s, v13.4h, v15.4h
  smlal2 v17.4s, v10.8h, v21.8h
  smlal2 v17.4s, v13.8h, v15.8h
  uzp2 v3.8h, v29.8h, v3.8h
  smlal2 v28.4s, v26.8h, v31.8h
  smlal2 v28.4s, v30.8h, v9.8h
  smlal v2.4s, v26.4h, v14.4h
  smlal v2.4s, v30.4h, v25.4h
  smlal v2.4s, v3.4h, v9.4h
  smlal2 v19.4s, v13.8h, v22.8h
  smlal2 v19.4s, v12.8h, v7.8h
  smlal v27.4s, v26.4h, v31.4h
  smlal2 v5.4s, v30.8h, v25.8h
  smlal v27.4s, v30.4h, v9.4h
  smlal2 v5.4s, v3.8h, v9.8h
  smlal v27.4s, v3.4h, v18.4h
  smlal2 v17.4s, v12.8h, v22.8h
  smlal v11.4s, v12.4h, v22.4h
  smlal2 v28.4s, v3.8h, v18.8h
  .p2align 4
Lfastpq_kem_key_row2_neon_loop:
  ldp q8, q26, [x4, #64]
  uzp1 v23.8h, v2.8h, v5.8h
  sqrdmulh v22.4s, v1.4s, v0.s[3]
  ldp q12, q7, [x3, #64]
  sqrdmulh v24.4s, v2.4s, v0.s[3]
  sqrdmulh v21.4s, v27.4s, v0.s[3]
  uzp2 v18.8h, v12.8h, v7.8h
  ldp q10, q14, [x5, #-928]
  uzp1 v13.8h, v12.8h, v7.8h
  sqrdmulh v2.4s, v19.4s, v0.s[3]
  sqrdmulh v30.4s, v5.4s, v0.s[3]
  uzp1 v20.8h, v8.8h, v26.8h
  ldp q25, q9, [x4, #96]
  add x4, x4, #64
  uzp1 v29.8h, v1.8h, v19.8h
  sqrdmulh v15.4s, v28.4s, v0.s[3]
  uzp1 v7.8h, v27.8h, v28.8h
  sxtl2 v28.4s, v13.8h
  sqrdmulh v1.4s, v11.4s, v0.s[3]
  sqrdmulh v12.4s, v17.4s, v0.s[3]
  uzp1 v12.8h, v1.8h, v12.8h
  uzp1 v19.8h, v21.8h, v15.8h
  ldp q3, q5, [x3, #96]
  uzp1 v31.8h, v3.8h, v5.8h
  add x3, x3, #64
  uzp1 v1.8h, v22.8h, v2.8h
  sxtl v2.4s, v18.4h
  sxtl v27.4s, v13.4h
  uzp1 v15.8h, v11.8h, v17.8h
  uzp1 v21.8h, v24.8h, v30.8h
  uzp2 v30.8h, v8.8h, v26.8h
  uzp2 v26.8h, v25.8h, v9.8h
  mls v15.8h, v12.8h, v0.h[0]
  uzp2 v8.8h, v3.8h, v5.8h
  sxtl2 v5.4s, v18.8h
  ldp q18, q3, [x5, #-896]
  mls v7.8h, v19.8h, v0.h[0]
  smlal2 v28.4s, v20.8h, v10.8h
  mls v23.8h, v21.8h, v0.h[0]
  ldp q13, q21, [x5, #-864]
  sxtl v11.4s, v8.4h
  mls v29.8h, v1.8h, v0.h[0]
  add v24.8h, v29.8h, v16.8h
  smlal v2.4s, v20.4h, v14.4h
  umin v29.8h, v29.8h, v24.8h
  smlal v27.4s, v20.4h, v10.4h
  sxtl2 v19.4s, v31.8h
  smlal2 v5.4s, v20.8h, v14.8h
  uzp1 v9.8h, v25.8h, v9.8h
  ldp q12, q25, [x7, #64]
  sxtl2 v17.4s, v8.8h
  smlal v11.4s, v9.4h, v3.4h
  ldp q8, q14, [x7, #96]
  sxtl v1.4s, v31.4h
  add v31.8h, v15.8h, v16.8h
  smlal v2.4s, v30.4h, v10.4h
  add x7, x7, #64
  smlal2 v19.4s, v9.8h, v18.8h
  smlal2 v17.4s, v9.8h, v3.8h
  add v3.8h, v23.8h, v16.8h
  smlal2 v19.4s, v26.8h, v21.8h
  uzp2 v20.8h, v8.8h, v14.8h
  smlal v1.4s, v9.4h, v18.4h
  smlal v27.4s, v30.4h, v13.4h
  add v24.8h, v7.8h, v16.8h
  umin v7.8h, v7.8h, v24.8h
  smlal v1.4s, v26.4h, v21.4h
  uzp1 v8.8h, v8.8h, v14.8h
  uzp1 v9.8h, v12.8h, v25.8h
  smlal2 v28.4s, v30.8h, v13.8h
  smlal2 v17.4s, v26.8h, v18.8h
  umin v24.8h, v23.8h, v3.8h
  smlal2 v5.4s, v30.8h, v10.8h
  umin v31.8h, v15.8h, v31.8h
  ldp q22, q23, [x5, #128]
  uzp2 v3.8h, v12.8h, v25.8h
  ldp q25, q14, [x5, #96]
  mov v12.16b, v7.16b
  smlal v1.4s, v8.4h, v22.4h
  smlal2 v28.4s, v9.8h, v25.8h
  sli v12.8h, v24.8h, #12
  smlal2 v19.4s, v8.8h, v22.8h
  ldp q15, q7, [x5, #160]
  add x5, x5, #96
  smlal v11.4s, v26.4h, v18.4h
  ushr v13.8h, v24.8h, #4
  smlal v1.4s, v20.4h, v7.4h
  tbl v21.16b, {v12.16b, v13.16b}, v6.16b
  smlal v11.4s, v8.4h, v23.4h
  smlal v2.4s, v9.4h, v14.4h
  smlal2 v17.4s, v8.8h, v23.8h
  mov v29.16b, v29.16b
  ushr v30.8h, v31.8h, #4
  smlal v27.4s, v9.4h, v25.4h
  smlal2 v5.4s, v9.8h, v14.8h
  sli v29.8h, v31.8h, #12
  tbl v10.16b, {v29.16b, v30.16b}, v4.16b
  smlal2 v5.4s, v3.8h, v25.8h
  smlal v2.4s, v3.4h, v25.4h
  tbl v9.16b, {v12.16b, v13.16b}, v4.16b
  stur q9, [x0]
  smlal2 v28.4s, v3.8h, v15.8h
  smlal2 v19.4s, v20.8h, v7.8h
  tbl v26.16b, {v29.16b, v30.16b}, v6.16b
  stur q21, [x0, #8]
  smlal v27.4s, v3.4h, v15.4h
  smlal2 v17.4s, v20.8h, v22.8h
  stur q10, [x0, #24]
  stur q26, [x0, #32]
  add x0, x0, #48
  smlal v11.4s, v20.4h, v22.4h
  subs x8, x8, #1
  b.ne Lfastpq_kem_key_row2_neon_loop
  sqrdmulh v23.4s, v28.4s, v0.s[3]
  sqrdmulh v26.4s, v11.4s, v0.s[3]
  sqrdmulh v21.4s, v17.4s, v0.s[3]
  uzp1 v30.8h, v27.8h, v28.8h
  uzp1 v26.8h, v26.8h, v21.8h
  uzp1 v18.8h, v11.8h, v17.8h
  uzp1 v9.8h, v1.8h, v19.8h
  sqrdmulh v14.4s, v1.4s, v0.s[3]
  sqrdmulh v8.4s, v19.4s, v0.s[3]
  uzp1 v31.8h, v14.8h, v8.8h
  mls v18.8h, v26.8h, v0.h[0]
  add v17.8h, v18.8h, v16.8h
  mls v9.8h, v31.8h, v0.h[0]
  sqrdmulh v20.4s, v27.4s, v0.s[3]
  uzp1 v26.8h, v20.8h, v23.8h
  sqrdmulh v11.4s, v2.4s, v0.s[3]
  sqrdmulh v15.4s, v5.4s, v0.s[3]
  uzp1 v13.8h, v11.8h, v15.8h
  add v29.8h, v9.8h, v16.8h
  umin v25.8h, v9.8h, v29.8h
  uzp1 v7.8h, v2.8h, v5.8h
  mls v7.8h, v13.8h, v0.h[0]
  mov v2.16b, v25.16b
  umin v24.8h, v18.8h, v17.8h
  ushr v3.8h, v24.8h, #4
  sli v2.8h, v24.8h, #12
  add v11.8h, v7.8h, v16.8h
  mls v30.8h, v26.8h, v0.h[0]
  add v15.8h, v30.8h, v16.8h
  umin v1.8h, v7.8h, v11.8h
  ushr v20.8h, v1.8h, #4
  umin v30.8h, v30.8h, v15.8h
  mov v19.16b, v30.16b
  tbl v0.16b, {v2.16b, v3.16b}, v6.16b
  tbl v27.16b, {v2.16b, v3.16b}, v4.16b
  sli v19.8h, v1.8h, #12
  tbl v9.16b, {v19.16b, v20.16b}, v6.16b
  stur q27, [x0, #24]
  tbl v5.16b, {v19.16b, v20.16b}, v4.16b
  stur q5, [x0]
  stur q0, [x0, #32]
  stur q9, [x0, #8]
  ldp d8, d9, [sp, #0]
  ldp d10, d11, [sp, #16]
  ldp d12, d13, [sp, #32]
  ldp d14, d15, [sp, #48]
  add sp, sp, #64
  .cfi_def_cfa 31, 0
  .cfi_restore 72
  .cfi_restore 73
  .cfi_restore 74
  .cfi_restore 75
  .cfi_restore 76
  .cfi_restore 77
  .cfi_restore 78
  .cfi_restore 79
  ret
FASTP_END fastpq_kem_key_row2_neon

FASTP_TEXT fastpq_kem_select2_neon
/* key if the ciphertexts are equal, else other. */
  .p2align 6
FASTP_LOCAL fastpq_kem_select2_neon
  movi v0.16b, #0
  movi v1.16b, #0
  mov x5, #12
  .p2align 4
Lfastpq_kem_select2_neon_loop:
  ldp q30, q20, [x3]
  ldp q21, q7, [x4]
  ldp q2, q26, [x4, #32]
  ldp q5, q23, [x3, #32]
  eor v16.16b, v30.16b, v21.16b
  eor v19.16b, v20.16b, v7.16b
  add x3, x3, #64
  eor v28.16b, v5.16b, v2.16b
  eor v26.16b, v23.16b, v26.16b
  orr v29.16b, v1.16b, v19.16b
  orr v5.16b, v0.16b, v16.16b
  orr v0.16b, v5.16b, v28.16b
  orr v1.16b, v29.16b, v26.16b
  add x4, x4, #64
  subs x5, x5, #1
  b.ne Lfastpq_kem_select2_neon_loop
  orr v3.16b, v0.16b, v1.16b
  umaxv s4, v3.4s
  dup v6.4s, v4.s[0]
  cmeq v17.4s, v6.4s, #0
  ldp q18, q22, [x2]
  ldp q24, q25, [x1]
  bit v18.16b, v24.16b, v17.16b
  bit v22.16b, v25.16b, v17.16b
  stp q18, q22, [x0]
  ret
FASTP_END fastpq_kem_select2_neon

FASTP_TEXT fastpq_kem_key_row3_neon
/* ByteEncode12 of a column of 3 products and noise, for 0 <= a < q, and e and the factors with |x| <= 17600. */
  .p2align 6
FASTP_LOCAL fastpq_kem_key_row3_neon
  sub sp, sp, #64
  .cfi_def_cfa 31, 64
  stp d8, d9, [sp, #0]
  stp d10, d11, [sp, #16]
  stp d12, d13, [sp, #32]
  stp d14, d15, [sp, #48]
  .cfi_offset 72, -64
  .cfi_offset 73, -56
  .cfi_offset 74, -48
  .cfi_offset 75, -40
  .cfi_offset 76, -32
  .cfi_offset 77, -24
  .cfi_offset 78, -16
  .cfi_offset 79, -8
  add x4, x1, #0
  ldp q8, q11, [x3]
  uzp1 v22.8h, v8.8h, v11.8h
  uzp2 v20.8h, v8.8h, v11.8h
  ldp q12, q26, [x4]
  ldp q13, q0, [x3, #32]
  sxtl2 v18.4s, v20.8h
  sxtl v25.4s, v22.4h
  uzp1 v3.8h, v13.8h, v0.8h
  uzp2 v24.8h, v13.8h, v0.8h
  uzp2 v15.8h, v12.8h, v26.8h
  add x5, x2, #1024
  FASTP_ADR x14, Lkem_neon_key_row3
  ldp q28, q31, [x4, #32]
  uzp1 v14.8h, v28.8h, v31.8h
  ldp q2, q21, [x5, #-992]
  ldr q5, [x14, #16]
  add x7, x4, #1728
  add x8, x7, #1728
  ldr q9, [x14, #48]
  sxtl2 v17.4s, v3.8h
  uzp1 v16.8h, v12.8h, v26.8h
  sxtl v8.4s, v24.4h
  ldp q7, q30, [x5, #-960]
  sxtl v0.4s, v3.4h
  sxtl2 v26.4s, v22.8h
  ldp q11, q4, [x7]
  ldp q29, q22, [x5, #-1024]
  ldp q13, q6, [x5]
  sxtl v1.4s, v20.4h
  smlal v25.4s, v16.4h, v29.4h
  smlal v8.4s, v14.4h, v21.4h
  uzp2 v23.8h, v28.8h, v31.8h
  smlal2 v18.4s, v16.8h, v22.8h
  smlal2 v17.4s, v14.8h, v2.8h
  ldp q31, q27, [x7, #32]
  smlal2 v17.4s, v23.8h, v30.8h
  uzp2 v20.8h, v11.8h, v4.8h
  smlal v0.4s, v14.4h, v2.4h
  smlal2 v26.4s, v16.8h, v29.8h
  uzp1 v28.8h, v11.8h, v4.8h
  smlal2 v18.4s, v15.8h, v29.8h
  sxtl2 v19.4s, v24.8h
  smlal2 v19.4s, v14.8h, v21.8h
  uzp2 v10.8h, v31.8h, v27.8h
  smlal2 v18.4s, v28.8h, v6.8h
  ldp q14, q11, [x8]
  smlal v1.4s, v16.4h, v22.4h
  smlal v1.4s, v15.4h, v29.4h
  add x9, x5, #2048
  smlal v1.4s, v28.4h, v6.4h
  smlal2 v18.4s, v20.8h, v13.8h
  ldp q21, q29, [x5, #64]
  ldp q12, q22, [x8, #32]
  smlal2 v26.4s, v15.8h, v7.8h
  uzp1 v3.8h, v14.8h, v11.8h
  smlal v25.4s, v15.4h, v7.4h
  uzp1 v27.8h, v31.8h, v27.8h
  smlal v0.4s, v23.4h, v30.4h
  ldr q6, [x14, #32]
  ldp q24, q4, [x5, #32]
  smlal v8.4s, v23.4h, v2.4h
  uzp2 v30.8h, v12.8h, v22.8h
  smlal2 v19.4s, v23.8h, v2.8h
  smlal v8.4s, v27.4h, v4.4h
  smlal2 v19.4s, v27.8h, v4.8h
  smlal2 v17.4s, v27.8h, v24.8h
  ldp q7, q23, [x9, #-992]
  smlal v0.4s, v27.4h, v24.4h
  smlal v8.4s, v10.4h, v24.4h
  smlal v25.4s, v28.4h, v13.4h
  smlal2 v26.4s, v28.8h, v13.8h
  smlal2 v26.4s, v20.8h, v21.8h
  ldp q16, q31, [x9, #-960]
  smlal2 v17.4s, v10.8h, v29.8h
  ldp q27, q28, [x9, #-1024]
  smlal2 v18.4s, v3.8h, v28.8h
  smlal v25.4s, v20.4h, v21.4h
  uzp2 v21.8h, v14.8h, v11.8h
  ldr q4, [x14]
  smlal v25.4s, v3.4h, v27.4h
  smlal2 v26.4s, v3.8h, v27.8h
  smlal v0.4s, v10.4h, v29.4h
  uzp1 v12.8h, v12.8h, v22.8h
  smlal v1.4s, v20.4h, v13.4h
  smlal v1.4s, v3.4h, v28.4h
  smlal v0.4s, v12.4h, v7.4h
  smlal2 v17.4s, v12.8h, v7.8h
  smlal2 v19.4s, v10.8h, v24.8h
  mov x10, #7
  .p2align 4
Lfastpq_kem_key_row3_neon_loop:
  ldp q29, q14, [x4, #64]
  ldp q22, q13, [x3, #96]
  uzp2 v2.8h, v29.8h, v14.8h
  ldp q10, q15, [x3, #64]
  smlal v8.4s, v12.4h, v23.4h
  smlal v25.4s, v21.4h, v16.4h
  smlal2 v19.4s, v12.8h, v23.8h
  uzp1 v23.8h, v22.8h, v13.8h
  uzp1 v11.8h, v10.8h, v15.8h
  smlal2 v18.4s, v21.8h, v27.8h
  uzp2 v20.8h, v22.8h, v13.8h
  smlal v8.4s, v30.4h, v7.4h
  ldp q28, q3, [x4, #96]
  smlal2 v26.4s, v21.8h, v16.8h
  sqrdmulh v16.4s, v26.4s, v4.s[3]
  uzp2 v22.8h, v10.8h, v15.8h
  sqrdmulh v15.4s, v25.4s, v4.s[3]
  uzp1 v16.8h, v15.8h, v16.8h
  ldp q15, q13, [x7, #96]
  smlal2 v17.4s, v30.8h, v31.8h
  smlal2 v19.4s, v30.8h, v7.8h
  uzp1 v7.8h, v25.8h, v26.8h
  uzp1 v12.8h, v8.8h, v19.8h
  smlal v0.4s, v30.4h, v31.4h
  smlal v1.4s, v21.4h, v27.4h
  uzp1 v27.8h, v1.8h, v18.8h
  uzp1 v21.8h, v28.8h, v3.8h
  uzp1 v31.8h, v29.8h, v14.8h
  sqrdmulh v30.4s, v18.4s, v4.s[3]
  sqrdmulh v10.4s, v1.4s, v4.s[3]
  sxtl2 v26.4s, v11.8h
  sxtl v1.4s, v22.4h
  sqrdmulh v14.4s, v0.4s, v4.s[3]
  sxtl v25.4s, v11.4h
  sqrdmulh v24.4s, v19.4s, v4.s[3]
  ldp q11, q29, [x5, #-928]
  mls v7.8h, v16.8h, v4.h[0]
  sxtl2 v18.4s, v22.8h
  sxtl2 v19.4s, v20.8h
  sqrdmulh v22.4s, v8.4s, v4.s[3]
  sqrdmulh v16.4s, v17.4s, v4.s[3]
  smlal v1.4s, v31.4h, v29.4h
  sxtl v8.4s, v20.4h
  uzp1 v20.8h, v14.8h, v16.8h
  uzp1 v14.8h, v0.8h, v17.8h
  smlal v25.4s, v31.4h, v11.4h
  mls v14.8h, v20.8h, v4.h[0]
  uzp1 v0.8h, v10.8h, v30.8h
  uzp1 v10.8h, v22.8h, v24.8h
  ldp q30, q24, [x5, #-864]
  mls v27.8h, v0.8h, v4.h[0]
  ldp q16, q0, [x5, #-896]
  smlal2 v18.4s, v31.8h, v29.8h
  smlal v25.4s, v2.4h, v30.4h
  smlal2 v26.4s, v31.8h, v11.8h
  add v22.8h, v7.8h, v5.8h
  sxtl2 v17.4s, v23.8h
  smlal2 v17.4s, v21.8h, v16.8h
  add v29.8h, v27.8h, v5.8h
  uzp2 v28.8h, v28.8h, v3.8h
  smlal2 v19.4s, v21.8h, v0.8h
  umin v27.8h, v27.8h, v29.8h
  smlal v8.4s, v21.4h, v0.4h
  mls v12.8h, v10.8h, v4.h[0]
  ldp q3, q10, [x7, #64]
  sxtl v0.4s, v23.4h
  umin v7.8h, v7.8h, v22.8h
  uzp2 v20.8h, v15.8h, v13.8h
  smlal2 v17.4s, v28.8h, v24.8h
  smlal v1.4s, v2.4h, v11.4h
  smlal2 v26.4s, v2.8h, v30.8h
  add x4, x4, #64
  add v30.8h, v12.8h, v5.8h
  smlal2 v18.4s, v2.8h, v11.8h
  ldp q31, q29, [x5, #96]
  smlal2 v19.4s, v28.8h, v16.8h
  uzp1 v23.8h, v15.8h, v13.8h
  mov v13.16b, v7.16b
  smlal v0.4s, v21.4h, v16.4h
  smlal v8.4s, v28.4h, v16.4h
  smlal v0.4s, v28.4h, v24.4h
  ldp q11, q2, [x8, #64]
  uzp1 v21.8h, v3.8h, v10.8h
  smlal v1.4s, v21.4h, v29.4h
  smlal v25.4s, v21.4h, v31.4h
  ldp q22, q15, [x5, #128]
  uzp2 v16.8h, v3.8h, v10.8h
  add x7, x7, #64
  smlal2 v26.4s, v21.8h, v31.8h
  add v3.8h, v14.8h, v5.8h
  smlal2 v18.4s, v21.8h, v29.8h
  umin v3.8h, v14.8h, v3.8h
  add x3, x3, #64
  umin v10.8h, v12.8h, v30.8h
  mov v29.16b, v3.16b
  smlal2 v17.4s, v23.8h, v22.8h
  smlal v0.4s, v23.4h, v22.4h
  sli v13.8h, v27.8h, #12
  uzp1 v24.8h, v11.8h, v2.8h
  smlal2 v19.4s, v23.8h, v15.8h
  ldp q28, q12, [x5, #160]
  smlal v25.4s, v16.4h, v28.4h
  ushr v14.8h, v27.8h, #4
  smlal2 v17.4s, v20.8h, v12.8h
  tbl v7.16b, {v13.16b, v14.16b}, v6.16b
  smlal v1.4s, v16.4h, v31.4h
  uzp2 v21.8h, v11.8h, v2.8h
  ldp q27, q2, [x9, #-928]
  smlal2 v19.4s, v20.8h, v22.8h
  ldp q11, q3, [x8, #96]
  smlal v0.4s, v20.4h, v12.4h
  uzp1 v12.8h, v11.8h, v3.8h
  ushr v30.8h, v10.8h, #4
  smlal v8.4s, v23.4h, v15.4h
  smlal2 v26.4s, v16.8h, v28.8h
  sli v29.8h, v10.8h, #12
  tbl v10.16b, {v29.16b, v30.16b}, v9.16b
  add x5, x5, #96
  smlal2 v18.4s, v16.8h, v31.8h
  stur q7, [x0]
  ldp q7, q23, [x9, #-896]
  smlal v25.4s, v24.4h, v27.4h
  ldp q16, q31, [x9, #-864]
  add x8, x8, #64
  tbl v30.16b, {v29.16b, v30.16b}, v6.16b
  smlal2 v18.4s, v24.8h, v2.8h
  smlal v1.4s, v24.4h, v2.4h
  tbl v15.16b, {v13.16b, v14.16b}, v9.16b
  stur q30, [x0, #24]
  stur q10, [x0, #32]
  smlal v8.4s, v20.4h, v22.4h
  add x9, x9, #96
  smlal v0.4s, v12.4h, v7.4h
  uzp2 v30.8h, v11.8h, v3.8h
  stur q15, [x0, #8]
  smlal2 v17.4s, v12.8h, v7.8h
  smlal2 v26.4s, v24.8h, v27.8h
  add x0, x0, #48
  subs x10, x10, #1
  b.ne Lfastpq_kem_key_row3_neon_loop
  smlal2 v19.4s, v12.8h, v23.8h
  smlal v1.4s, v21.4h, v27.4h
  sqrdmulh v29.4s, v1.4s, v4.s[3]
  smlal v25.4s, v21.4h, v16.4h
  smlal v0.4s, v30.4h, v31.4h
  smlal2 v26.4s, v21.8h, v16.8h
  smlal2 v18.4s, v21.8h, v27.8h
  smlal2 v19.4s, v30.8h, v7.8h
  sqrdmulh v10.4s, v18.4s, v4.s[3]
  uzp1 v20.8h, v29.8h, v10.8h
  smlal2 v17.4s, v30.8h, v31.8h
  uzp1 v2.8h, v0.8h, v17.8h
  uzp1 v31.8h, v25.8h, v26.8h
  sqrdmulh v10.4s, v25.4s, v4.s[3]
  sqrdmulh v21.4s, v0.4s, v4.s[3]
  smlal v8.4s, v12.4h, v23.4h
  sqrdmulh v15.4s, v26.4s, v4.s[3]
  uzp1 v12.8h, v10.8h, v15.8h
  smlal v8.4s, v30.4h, v7.4h
  uzp1 v13.8h, v1.8h, v18.8h
  sqrdmulh v3.4s, v17.4s, v4.s[3]
  uzp1 v3.8h, v21.8h, v3.8h
  mls v31.8h, v12.8h, v4.h[0]
  add v25.8h, v31.8h, v5.8h
  umin v23.8h, v31.8h, v25.8h
  mov v23.16b, v23.16b
  mls v2.8h, v3.8h, v4.h[0]
  sqrdmulh v28.4s, v19.4s, v4.s[3]
  add v14.8h, v2.8h, v5.8h
  uzp1 v15.8h, v8.8h, v19.8h
  umin v22.8h, v2.8h, v14.8h
  sqrdmulh v16.4s, v8.4s, v4.s[3]
  uzp1 v28.8h, v16.8h, v28.8h
  mls v15.8h, v28.8h, v4.h[0]
  add v30.8h, v15.8h, v5.8h
  mls v13.8h, v20.8h, v4.h[0]
  umin v14.8h, v15.8h, v30.8h
  add v5.8h, v13.8h, v5.8h
  mov v3.16b, v22.16b
  sli v3.8h, v14.8h, #12
  ushr v4.8h, v14.8h, #4
  umin v15.8h, v13.8h, v5.8h
  ushr v24.8h, v15.8h, #4
  tbl v25.16b, {v3.16b, v4.16b}, v9.16b
  sli v23.8h, v15.8h, #12
  tbl v16.16b, {v3.16b, v4.16b}, v6.16b
  tbl v12.16b, {v23.16b, v24.16b}, v6.16b
  stur q16, [x0, #24]
  stur q12, [x0]
  stur q25, [x0, #32]
  tbl v31.16b, {v23.16b, v24.16b}, v9.16b
  stur q31, [x0, #8]
  ldp d8, d9, [sp, #0]
  ldp d10, d11, [sp, #16]
  ldp d12, d13, [sp, #32]
  ldp d14, d15, [sp, #48]
  add sp, sp, #64
  .cfi_def_cfa 31, 0
  .cfi_restore 72
  .cfi_restore 73
  .cfi_restore 74
  .cfi_restore 75
  .cfi_restore 76
  .cfi_restore 77
  .cfi_restore 78
  .cfi_restore 79
  ret
FASTP_END fastpq_kem_key_row3_neon

FASTP_TEXT fastpq_kem_select3_neon
/* key if the ciphertexts are equal, else other. */
  .p2align 6
FASTP_LOCAL fastpq_kem_select3_neon
  movi v0.16b, #0
  movi v1.16b, #0
  mov x5, #17
  .p2align 4
Lfastpq_kem_select3_neon_loop:
  ldp q30, q20, [x3]
  ldp q21, q7, [x4]
  ldp q2, q26, [x4, #32]
  ldp q5, q23, [x3, #32]
  eor v16.16b, v30.16b, v21.16b
  eor v19.16b, v20.16b, v7.16b
  add x3, x3, #64
  eor v28.16b, v5.16b, v2.16b
  eor v26.16b, v23.16b, v26.16b
  orr v29.16b, v1.16b, v19.16b
  orr v5.16b, v0.16b, v16.16b
  orr v0.16b, v5.16b, v28.16b
  orr v1.16b, v29.16b, v26.16b
  add x4, x4, #64
  subs x5, x5, #1
  b.ne Lfastpq_kem_select3_neon_loop
  orr v3.16b, v0.16b, v1.16b
  umaxv s4, v3.4s
  dup v6.4s, v4.s[0]
  cmeq v17.4s, v6.4s, #0
  ldp q18, q22, [x2]
  ldp q24, q25, [x1]
  bit v18.16b, v24.16b, v17.16b
  bit v22.16b, v25.16b, v17.16b
  stp q18, q22, [x0]
  ret
FASTP_END fastpq_kem_select3_neon

FASTP_TEXT fastpq_kem_key_row4_neon
/* ByteEncode12 of a column of 4 products and noise, for 0 <= a < q, and e and the factors with |x| <= 17600. */
  .p2align 6
FASTP_LOCAL fastpq_kem_key_row4_neon
  sub sp, sp, #64
  .cfi_def_cfa 31, 64
  stp d8, d9, [sp, #0]
  stp d10, d11, [sp, #16]
  stp d12, d13, [sp, #32]
  stp d14, d15, [sp, #48]
  .cfi_offset 72, -64
  .cfi_offset 73, -56
  .cfi_offset 74, -48
  .cfi_offset 75, -40
  .cfi_offset 76, -32
  .cfi_offset 77, -24
  .cfi_offset 78, -16
  .cfi_offset 79, -8
  ldp q12, q18, [x3, #32]
  add x4, x1, #0
  ldp q9, q3, [x3]
  uzp2 v13.8h, v9.8h, v3.8h
  uzp1 v31.8h, v12.8h, v18.8h
  sxtl2 v4.4s, v31.8h
  add x5, x2, #1024
  ldp q16, q6, [x4, #32]
  ldp q22, q24, [x5, #-1024]
  uzp2 v27.8h, v16.8h, v6.8h
  uzp1 v20.8h, v9.8h, v3.8h
  uzp1 v11.8h, v16.8h, v6.8h
  ldp q9, q30, [x4]
  uzp2 v7.8h, v9.8h, v30.8h
  ldp q29, q21, [x5, #-960]
  ldp q15, q5, [x5, #-992]
  smlal2 v4.4s, v11.8h, v15.8h
  FASTP_ADR x15, Lkem_neon_key_row4
  uzp1 v2.8h, v9.8h, v30.8h
  sxtl v1.4s, v13.4h
  sxtl v25.4s, v20.4h
  smlal v25.4s, v2.4h, v22.4h
  uzp2 v3.8h, v12.8h, v18.8h
  add x7, x4, #2304
  add x8, x7, #2304
  smlal v1.4s, v2.4h, v24.4h
  sxtl2 v19.4s, v3.8h
  smlal2 v19.4s, v11.8h, v5.8h
  sxtl v0.4s, v31.4h
  sxtl v8.4s, v3.4h
  smlal2 v4.4s, v27.8h, v21.8h
  ldp q12, q6, [x7, #32]
  smlal2 v19.4s, v27.8h, v15.8h
  mov x11, #7
  smlal v0.4s, v11.4h, v15.4h
  smlal v8.4s, v11.4h, v5.4h
  uzp1 v16.8h, v12.8h, v6.8h
  sxtl2 v26.4s, v20.8h
  ldp q14, q3, [x7]
  ldp q31, q18, [x8]
  smlal2 v26.4s, v2.8h, v22.8h
  sxtl2 v17.4s, v13.8h
  uzp1 v9.8h, v14.8h, v3.8h
  smlal v25.4s, v7.4h, v29.4h
  ldp q5, q30, [x5, #64]
  smlal2 v26.4s, v7.8h, v29.8h
  smlal v8.4s, v27.4h, v15.4h
  smlal v1.4s, v7.4h, v22.4h
  smlal2 v17.4s, v2.8h, v24.8h
  smlal2 v17.4s, v7.8h, v22.8h
  ldp q23, q22, [x5]
  smlal v1.4s, v9.4h, v22.4h
  ldp q13, q20, [x5, #32]
  uzp2 v10.8h, v12.8h, v6.8h
  smlal v8.4s, v16.4h, v20.4h
  smlal v0.4s, v27.4h, v21.4h
  smlal v0.4s, v16.4h, v13.4h
  add x9, x5, #2048
  ldp q21, q2, [x9, #-992]
  ldr q24, [x15, #48]
  ldr q6, [x15]
  smlal2 v19.4s, v16.8h, v20.8h
  ldp q11, q27, [x8, #32]
  smlal2 v26.4s, v9.8h, v23.8h
  smlal2 v4.4s, v16.8h, v13.8h
  smlal2 v17.4s, v9.8h, v22.8h
  smlal2 v19.4s, v10.8h, v13.8h
  uzp2 v15.8h, v14.8h, v3.8h
  uzp2 v20.8h, v31.8h, v18.8h
  ldp q14, q12, [x9, #-960]
  smlal v25.4s, v9.4h, v23.4h
  smlal v0.4s, v10.4h, v30.4h
  uzp1 v22.8h, v31.8h, v18.8h
  smlal2 v17.4s, v15.8h, v23.8h
  smlal2 v4.4s, v10.8h, v30.8h
  smlal v8.4s, v10.4h, v13.4h
  smlal2 v26.4s, v15.8h, v5.8h
  smlal v1.4s, v15.4h, v23.4h
  add x10, x8, #2304
  ldp q16, q10, [x9, #-1024]
  smlal2 v17.4s, v22.8h, v10.8h
  smlal2 v26.4s, v22.8h, v16.8h
  ldp q3, q28, [x10, #32]
  uzp1 v31.8h, v11.8h, v27.8h
  smlal2 v19.4s, v31.8h, v2.8h
  smlal v25.4s, v15.4h, v5.4h
  ldp q30, q5, [x9]
  uzp2 v29.8h, v11.8h, v27.8h
  ldr q9, [x15, #16]
  smlal2 v4.4s, v31.8h, v21.8h
  uzp2 v23.8h, v3.8h, v28.8h
  uzp1 v18.8h, v3.8h, v28.8h
  smlal v0.4s, v31.4h, v21.4h
  ldp q15, q13, [x10]
  smlal v25.4s, v22.4h, v16.4h
  uzp1 v7.8h, v15.8h, v13.8h
  smlal v8.4s, v31.4h, v2.4h
  ldp q28, q2, [x9, #32]
  smlal v0.4s, v29.4h, v12.4h
  uzp2 v31.8h, v15.8h, v13.8h
  smlal v1.4s, v22.4h, v10.4h
  smlal v1.4s, v20.4h, v16.4h
  ldr q10, [x15, #32]
  smlal2 v26.4s, v20.8h, v14.8h
  smlal v25.4s, v20.4h, v14.4h
  smlal2 v4.4s, v29.8h, v12.8h
  .p2align 4
Lfastpq_kem_key_row4_neon_loop:
  smlal2 v26.4s, v7.8h, v30.8h
  smlal2 v19.4s, v29.8h, v21.8h
  smlal v8.4s, v29.4h, v21.4h
  ldp q12, q3, [x3, #64]
  smlal v1.4s, v7.4h, v5.4h
  smlal2 v17.4s, v20.8h, v16.8h
  ldp q13, q21, [x4, #96]
  smlal2 v19.4s, v18.8h, v2.8h
  smlal2 v19.4s, v23.8h, v28.8h
  uzp1 v29.8h, v13.8h, v21.8h
  ldp q27, q11, [x9, #64]
  smlal2 v4.4s, v18.8h, v28.8h
  ldp q14, q20, [x4, #64]
  uzp2 v16.8h, v13.8h, v21.8h
  ldp q13, q15, [x3, #96]
  uzp2 v22.8h, v13.8h, v15.8h
  smlal v25.4s, v7.4h, v30.4h
  uzp1 v21.8h, v14.8h, v20.8h
  smlal v25.4s, v31.4h, v27.4h
  uzp2 v20.8h, v14.8h, v20.8h
  smlal2 v17.4s, v7.8h, v5.8h
  smlal2 v26.4s, v31.8h, v27.8h
  uzp1 v14.8h, v25.8h, v26.8h
  uzp1 v5.8h, v12.8h, v3.8h
  smlal v0.4s, v18.4h, v28.4h
  smlal v8.4s, v18.4h, v2.4h
  smlal v8.4s, v23.4h, v28.4h
  uzp1 v7.8h, v13.8h, v15.8h
  ldp q2, q15, [x7, #64]
  uzp2 v3.8h, v12.8h, v3.8h
  ldp q13, q27, [x7, #96]
  sqrdmulh v18.4s, v26.4s, v6.s[3]
  sxtl2 v26.4s, v5.8h
  add x4, x4, #64
  smlal v1.4s, v31.4h, v30.4h
  smlal2 v17.4s, v31.8h, v30.8h
  uzp1 v31.8h, v13.8h, v27.8h
  sqrdmulh v28.4s, v17.4s, v6.s[3]
  uzp2 v27.8h, v13.8h, v27.8h
  sqrdmulh v13.4s, v8.4s, v6.s[3]
  uzp1 v30.8h, v2.8h, v15.8h
  uzp2 v2.8h, v2.8h, v15.8h
  sqrdmulh v15.4s, v25.4s, v6.s[3]
  sqrdmulh v12.4s, v19.4s, v6.s[3]
  sxtl v25.4s, v5.4h
  smlal v0.4s, v23.4h, v11.4h
  uzp1 v15.8h, v15.8h, v18.8h
  mls v14.8h, v15.8h, v6.h[0]
  uzp1 v12.8h, v13.8h, v12.8h
  smlal2 v4.4s, v23.8h, v11.8h
  uzp1 v11.8h, v0.8h, v4.8h
  uzp1 v8.8h, v8.8h, v19.8h
  sqrdmulh v13.4s, v1.4s, v6.s[3]
  sqrdmulh v15.4s, v0.4s, v6.s[3]
  uzp1 v13.8h, v13.8h, v28.8h
  ldp q19, q28, [x5, #-928]
  uzp1 v5.8h, v1.8h, v17.8h
  mls v5.8h, v13.8h, v6.h[0]
  sqrdmulh v18.4s, v4.4s, v6.s[3]
  sxtl2 v17.4s, v3.8h
  sxtl v1.4s, v3.4h
  smlal2 v17.4s, v21.8h, v28.8h
  add v3.8h, v14.8h, v9.8h
  smlal2 v26.4s, v21.8h, v19.8h
  sxtl2 v4.4s, v7.8h
  sxtl v0.4s, v7.4h
  smlal v1.4s, v21.4h, v28.4h
  ldp q7, q23, [x5, #-896]
  smlal v0.4s, v29.4h, v7.4h
  mls v8.8h, v12.8h, v6.h[0]
  add v13.8h, v8.8h, v9.8h
  uzp1 v18.8h, v15.8h, v18.8h
  mls v11.8h, v18.8h, v6.h[0]
  add v12.8h, v5.8h, v9.8h
  ldp q18, q15, [x5, #-864]
  smlal v25.4s, v21.4h, v19.4h
  smlal v0.4s, v16.4h, v15.4h
  umin v13.8h, v8.8h, v13.8h
  umin v12.8h, v5.8h, v12.8h
  smlal2 v26.4s, v20.8h, v18.8h
  ldp q28, q5, [x5, #96]
  sxtl v8.4s, v22.4h
  smlal v8.4s, v29.4h, v23.4h
  umin v21.8h, v14.8h, v3.8h
  smlal2 v17.4s, v20.8h, v19.8h
  smlal v1.4s, v20.4h, v19.4h
  sxtl2 v19.4s, v22.8h
  ushr v22.8h, v12.8h, #4
  smlal2 v19.4s, v29.8h, v23.8h
  ldp q3, q23, [x8, #64]
  smlal v25.4s, v20.4h, v18.4h
  mov v21.16b, v21.16b
  smlal2 v19.4s, v16.8h, v7.8h
  uzp2 v20.8h, v3.8h, v23.8h
  smlal v25.4s, v30.4h, v28.4h
  add v18.8h, v11.8h, v9.8h
  umin v14.8h, v11.8h, v18.8h
  smlal2 v4.4s, v29.8h, v7.8h
  mov v11.16b, v14.16b
  ldp q18, q14, [x5, #128]
  smlal v0.4s, v31.4h, v18.4h
  smlal2 v17.4s, v30.8h, v5.8h
  smlal v8.4s, v16.4h, v7.4h
  sli v21.8h, v12.8h, #12
  ushr v12.8h, v13.8h, #4
  ldp q29, q7, [x5, #160]
  sli v11.8h, v13.8h, #12
  smlal v1.4s, v30.4h, v5.4h
  uzp1 v5.8h, v3.8h, v23.8h
  smlal v8.4s, v31.4h, v14.4h
  smlal v25.4s, v2.4h, v29.4h
  smlal2 v26.4s, v30.8h, v28.8h
  smlal2 v4.4s, v16.8h, v15.8h
  smlal v0.4s, v27.4h, v7.4h
  smlal2 v4.4s, v31.8h, v18.8h
  smlal2 v19.4s, v31.8h, v14.8h
  tbl v14.16b, {v11.16b, v12.16b}, v24.16b
  tbl v13.16b, {v21.16b, v22.16b}, v10.16b
  add x5, x5, #96
  ldp q30, q31, [x8, #96]
  smlal2 v17.4s, v2.8h, v28.8h
  stur q13, [x0]
  smlal2 v26.4s, v2.8h, v29.8h
  tbl v29.16b, {v21.16b, v22.16b}, v24.16b
  ldp q16, q23, [x9, #-928]
  smlal2 v26.4s, v5.8h, v16.8h
  smlal v8.4s, v27.4h, v18.4h
  tbl v12.16b, {v11.16b, v12.16b}, v10.16b
  ldp q22, q15, [x10, #64]
  smlal v1.4s, v2.4h, v28.4h
  smlal2 v4.4s, v27.8h, v7.8h
  uzp1 v3.8h, v30.8h, v31.8h
  add x7, x7, #64
  ldp q13, q11, [x10, #96]
  add x10, x10, #64
  smlal2 v17.4s, v5.8h, v23.8h
  smlal2 v19.4s, v27.8h, v18.8h
  ldp q21, q27, [x9, #-896]
  smlal v0.4s, v3.4h, v21.4h
  stur q12, [x0, #24]
  smlal2 v4.4s, v3.8h, v21.8h
  uzp1 v7.8h, v22.8h, v15.8h
  smlal v25.4s, v5.4h, v16.4h
  ldp q12, q28, [x9, #-864]
  smlal v25.4s, v20.4h, v12.4h
  stur q29, [x0, #8]
  uzp2 v29.8h, v30.8h, v31.8h
  smlal v1.4s, v5.4h, v23.4h
  stur q14, [x0, #32]
  smlal2 v19.4s, v3.8h, v27.8h
  uzp2 v31.8h, v22.8h, v15.8h
  smlal2 v4.4s, v29.8h, v28.8h
  ldp q30, q5, [x9, #96]
  smlal2 v26.4s, v20.8h, v12.8h
  uzp1 v18.8h, v13.8h, v11.8h
  add x0, x0, #48
  smlal v8.4s, v3.4h, v27.4h
  smlal v0.4s, v29.4h, v28.4h
  add x8, x8, #64
  ldp q28, q2, [x9, #128]
  smlal v1.4s, v20.4h, v16.4h
  add x9, x9, #96
  uzp2 v23.8h, v13.8h, v11.8h
  add x3, x3, #64
  subs x11, x11, #1
  b.ne Lfastpq_kem_key_row4_neon_loop
  smlal2 v19.4s, v29.8h, v21.8h
  smlal v25.4s, v7.4h, v30.4h
  smlal2 v19.4s, v18.8h, v2.8h
  smlal2 v4.4s, v18.8h, v28.8h
  smlal2 v19.4s, v23.8h, v28.8h
  smlal v1.4s, v7.4h, v5.4h
  smlal v8.4s, v29.4h, v21.4h
  smlal2 v17.4s, v20.8h, v16.8h
  smlal2 v17.4s, v7.8h, v5.8h
  smlal v0.4s, v18.4h, v28.4h
  ldp q27, q15, [x9, #64]
  smlal2 v26.4s, v7.8h, v30.8h
  smlal v25.4s, v31.4h, v27.4h
  smlal2 v17.4s, v31.8h, v30.8h
  sqrdmulh v21.4s, v25.4s, v6.s[3]
  smlal v1.4s, v31.4h, v30.4h
  smlal2 v26.4s, v31.8h, v27.8h
  uzp1 v31.8h, v1.8h, v17.8h
  smlal v8.4s, v18.4h, v2.4h
  uzp1 v18.8h, v25.8h, v26.8h
  smlal v0.4s, v23.4h, v15.4h
  smlal2 v4.4s, v23.8h, v15.8h
  uzp1 v13.8h, v0.8h, v4.8h
  sqrdmulh v29.4s, v26.4s, v6.s[3]
  uzp1 v16.8h, v21.8h, v29.8h
  mls v18.8h, v16.8h, v6.h[0]
  sqrdmulh v7.4s, v1.4s, v6.s[3]
  sqrdmulh v22.4s, v17.4s, v6.s[3]
  uzp1 v15.8h, v7.8h, v22.8h
  mls v31.8h, v15.8h, v6.h[0]
  smlal v8.4s, v23.4h, v28.4h
  sqrdmulh v2.4s, v8.4s, v6.s[3]
  sqrdmulh v20.4s, v19.4s, v6.s[3]
  sqrdmulh v22.4s, v0.4s, v6.s[3]
  add v7.8h, v18.8h, v9.8h
  umin v12.8h, v18.8h, v7.8h
  mov v7.16b, v12.16b
  uzp1 v26.8h, v2.8h, v20.8h
  uzp1 v21.8h, v8.8h, v19.8h
  sqrdmulh v29.4s, v4.4s, v6.s[3]
  add v3.8h, v31.8h, v9.8h
  umin v11.8h, v31.8h, v3.8h
  sli v7.8h, v11.8h, #12
  uzp1 v14.8h, v22.8h, v29.8h
  ushr v8.8h, v11.8h, #4
  mls v13.8h, v14.8h, v6.h[0]
  mls v21.8h, v26.8h, v6.h[0]
  add v15.8h, v21.8h, v9.8h
  umin v19.8h, v21.8h, v15.8h
  add v23.8h, v13.8h, v9.8h
  tbl v20.16b, {v7.16b, v8.16b}, v24.16b
  umin v21.8h, v13.8h, v23.8h
  tbl v16.16b, {v7.16b, v8.16b}, v10.16b
  stur q16, [x0]
  mov v21.16b, v21.16b
  sli v21.8h, v19.8h, #12
  ushr v22.8h, v19.8h, #4
  tbl v9.16b, {v21.16b, v22.16b}, v24.16b
  tbl v6.16b, {v21.16b, v22.16b}, v10.16b
  stur q6, [x0, #24]
  stur q9, [x0, #32]
  stur q20, [x0, #8]
  ldp d8, d9, [sp, #0]
  ldp d10, d11, [sp, #16]
  ldp d12, d13, [sp, #32]
  ldp d14, d15, [sp, #48]
  add sp, sp, #64
  .cfi_def_cfa 31, 0
  .cfi_restore 72
  .cfi_restore 73
  .cfi_restore 74
  .cfi_restore 75
  .cfi_restore 76
  .cfi_restore 77
  .cfi_restore 78
  .cfi_restore 79
  ret
FASTP_END fastpq_kem_key_row4_neon

FASTP_TEXT fastpq_kem_select4_neon
/* key if the ciphertexts are equal, else other. */
  .p2align 6
FASTP_LOCAL fastpq_kem_select4_neon
  movi v0.16b, #0
  movi v1.16b, #0
  mov x5, #7
  .p2align 4
Lfastpq_kem_select4_neon_loop:
  ldp q24, q4, [x3]
  ldp q20, q23, [x4]
  ldp q5, q17, [x4, #32]
  eor v25.16b, v24.16b, v20.16b
  ldp q19, q3, [x3, #32]
  ldp q30, q6, [x4, #64]
  ldp q27, q18, [x3, #64]
  eor v24.16b, v4.16b, v23.16b
  orr v26.16b, v0.16b, v25.16b
  ldp q28, q25, [x3, #128]
  orr v21.16b, v1.16b, v24.16b
  eor v22.16b, v3.16b, v17.16b
  eor v1.16b, v19.16b, v5.16b
  ldp q2, q7, [x4, #96]
  ldp q16, q29, [x3, #96]
  orr v31.16b, v26.16b, v1.16b
  ldp q3, q4, [x3, #160]
  orr v24.16b, v21.16b, v22.16b
  eor v0.16b, v27.16b, v30.16b
  eor v20.16b, v18.16b, v6.16b
  eor v1.16b, v29.16b, v7.16b
  eor v22.16b, v16.16b, v2.16b
  orr v23.16b, v31.16b, v0.16b
  orr v24.16b, v24.16b, v20.16b
  ldp q21, q29, [x4, #128]
  ldp q26, q6, [x3, #192]
  add x3, x3, #224
  orr v31.16b, v23.16b, v22.16b
  ldp q17, q27, [x4, #192]
  ldp q0, q5, [x4, #160]
  orr v20.16b, v24.16b, v1.16b
  add x4, x4, #224
  eor v2.16b, v28.16b, v21.16b
  eor v23.16b, v25.16b, v29.16b
  orr v29.16b, v20.16b, v23.16b
  orr v20.16b, v31.16b, v2.16b
  eor v7.16b, v3.16b, v0.16b
  eor v0.16b, v4.16b, v5.16b
  eor v16.16b, v26.16b, v17.16b
  eor v31.16b, v6.16b, v27.16b
  orr v7.16b, v20.16b, v7.16b
  orr v4.16b, v29.16b, v0.16b
  orr v1.16b, v4.16b, v31.16b
  orr v0.16b, v7.16b, v16.16b
  subs x5, x5, #1
  b.ne Lfastpq_kem_select4_neon_loop
  orr v19.16b, v0.16b, v1.16b
  umaxv s30, v19.4s
  dup v18.4s, v30.s[0]
  cmeq v22.4s, v18.4s, #0
  ldp q1, q24, [x2]
  ldp q21, q28, [x1]
  bit v1.16b, v21.16b, v22.16b
  bit v24.16b, v28.16b, v22.16b
  stp q1, q24, [x0]
  ret
FASTP_END fastpq_kem_select4_neon

FASTP_TEXT fastpq_kem_pack12_neon
/* ByteEncode12 of a modulo q, for |a| <= 17600. */
  .p2align 6
FASTP_LOCAL fastpq_kem_pack12_neon
  FASTP_ADR x8, Lkem_neon_pack12
  ldr q0, [x8]
  ldr q3, [x8, #48]
  mov x3, #4
  ldr q1, [x8, #16]
  ldr q2, [x8, #32]
  .p2align 4
Lfastpq_kem_pack12_neon_loop:
  ld2 {v4.8h, v5.8h}, [x1], #32
  ld2 {v6.8h, v7.8h}, [x1], #32
  sqrdmulh v26.8h, v7.8h, v0.h[3]
  sqrdmulh v17.8h, v5.8h, v0.h[3]
  ld2 {v18.8h, v19.8h}, [x1], #32
  sqrdmulh v21.8h, v6.8h, v0.h[3]
  mls v7.8h, v26.8h, v0.h[0]
  sqrdmulh v31.8h, v4.8h, v0.h[3]
  mls v5.8h, v17.8h, v0.h[0]
  add v24.8h, v7.8h, v1.8h
  sqrdmulh v16.8h, v19.8h, v0.h[3]
  mls v4.8h, v31.8h, v0.h[0]
  add v25.8h, v4.8h, v1.8h
  mls v19.8h, v16.8h, v0.h[0]
  mls v6.8h, v21.8h, v0.h[0]
  ld2 {v22.8h, v23.8h}, [x1], #32
  add v26.8h, v5.8h, v1.8h
  sqrdmulh v31.8h, v18.8h, v0.h[3]
  mls v18.8h, v31.8h, v0.h[0]
  add v20.8h, v6.8h, v1.8h
  sqrdmulh v17.8h, v23.8h, v0.h[3]
  mls v23.8h, v17.8h, v0.h[0]
  add v29.8h, v23.8h, v1.8h
  add v28.8h, v19.8h, v1.8h
  sqrdmulh v21.8h, v22.8h, v0.h[3]
  umin v27.8h, v5.8h, v26.8h
  mls v22.8h, v21.8h, v0.h[0]
  umin v23.8h, v23.8h, v29.8h
  umin v21.8h, v19.8h, v28.8h
  add v30.8h, v18.8h, v1.8h
  ushr v17.8h, v21.8h, #4
  umin v5.8h, v18.8h, v30.8h
  add v19.8h, v22.8h, v1.8h
  mov v16.16b, v5.16b
  umin v31.8h, v6.8h, v20.8h
  umin v20.8h, v4.8h, v25.8h
  umin v5.8h, v7.8h, v24.8h
  mov v30.16b, v31.16b
  sli v30.8h, v5.8h, #12
  ushr v31.8h, v5.8h, #4
  ushr v29.8h, v27.8h, #4
  umin v19.8h, v22.8h, v19.8h
  mov v18.16b, v19.16b
  sli v18.8h, v23.8h, #12
  sli v16.8h, v21.8h, #12
  tbl v21.16b, {v16.16b, v17.16b}, v2.16b
  mov v28.16b, v20.16b
  sli v28.8h, v27.8h, #12
  tbl v5.16b, {v28.16b, v29.16b}, v3.16b
  tbl v19.16b, {v28.16b, v29.16b}, v2.16b
  tbl v4.16b, {v16.16b, v17.16b}, v3.16b
  stur q19, [x0]
  tbl v17.16b, {v30.16b, v31.16b}, v2.16b
  tbl v29.16b, {v30.16b, v31.16b}, v3.16b
  ushr v19.8h, v23.8h, #4
  stur q5, [x0, #8]
  stur q21, [x0, #48]
  tbl v30.16b, {v18.16b, v19.16b}, v2.16b
  stur q17, [x0, #24]
  stur q29, [x0, #32]
  tbl v7.16b, {v18.16b, v19.16b}, v3.16b
  stur q30, [x0, #72]
  stur q4, [x0, #56]
  stur q7, [x0, #80]
  add x0, x0, #96
  subs x3, x3, #1
  b.ne Lfastpq_kem_pack12_neon_loop
  ret
FASTP_END fastpq_kem_pack12_neon

FASTP_TEXT fastpq_kem_unpack12_neon
/* ByteDecode12; returns nonzero if a number is q or more. */
  .p2align 6
FASTP_LOCAL fastpq_kem_unpack12_neon
  movi v0.16b, #0
  FASTP_ADR x13, Lkem_neon_unpack12
  ldr q4, [x13, #32]
  ldr q3, [x13, #16]
  movi v1.16b, #0
  ldr q2, [x13]
  ldr q5, [x13, #48]
  mov x3, #4
  ldr q6, [x13, #64]
  ldr q7, [x13, #80]
  .p2align 4
Lfastpq_kem_unpack12_neon_loop:
  ld1 {v16.16b, v17.16b, v18.16b}, [x1], #48
  tbl v25.16b, {v16.16b}, v3.16b
  ld1 {v19.16b, v20.16b, v21.16b}, [x1], #48
  tbl v16.16b, {v16.16b, v17.16b}, v5.16b
  tbl v31.16b, {v19.16b, v20.16b}, v5.16b
  tbl v23.16b, {v19.16b}, v3.16b
  tbl v28.16b, {v18.16b}, v7.16b
  tbl v30.16b, {v17.16b, v18.16b}, v6.16b
  ushl v25.8h, v25.8h, v4.8h
  bic v25.8h, #240, lsl #8
  ushl v19.8h, v23.8h, v4.8h
  ushl v16.8h, v16.8h, v4.8h
  bic v16.8h, #240, lsl #8
  tbl v22.16b, {v20.16b, v21.16b}, v6.16b
  tbl v26.16b, {v21.16b}, v7.16b
  bic v19.8h, #240, lsl #8
  ushl v18.8h, v31.8h, v4.8h
  ushl v23.8h, v28.8h, v4.8h
  bic v18.8h, #240, lsl #8
  stp q19, q18, [x0, #64]
  umax v20.8h, v0.8h, v25.8h
  bic v23.8h, #240, lsl #8
  ushl v29.8h, v26.8h, v4.8h
  ushl v28.8h, v30.8h, v4.8h
  stp q25, q16, [x0]
  ushl v17.8h, v22.8h, v4.8h
  umax v31.8h, v1.8h, v19.8h
  bic v28.8h, #240, lsl #8
  umax v1.8h, v20.8h, v16.8h
  umax v20.8h, v31.8h, v18.8h
  umax v19.8h, v1.8h, v28.8h
  bic v29.8h, #240, lsl #8
  bic v17.8h, #240, lsl #8
  stp q28, q23, [x0, #32]
  stp q17, q29, [x0, #96]
  add x0, x0, #128
  umax v17.8h, v20.8h, v17.8h
  umax v1.8h, v17.8h, v29.8h
  umax v0.8h, v19.8h, v23.8h
  subs x3, x3, #1
  b.ne Lfastpq_kem_unpack12_neon_loop
  umax v29.8h, v0.8h, v1.8h
  cmhs v29.8h, v29.8h, v2.8h
  umaxv h31, v29.8h
  umov w0, v31.h[0]
  ret
FASTP_END fastpq_kem_unpack12_neon

FASTP_TEXT fastpq_kem_sample_neon
/* Algorithm 7 on blocks of 168 bytes. Branches and addresses depend on the bytes. For public data. */
  .p2align 6
FASTP_LOCAL fastpq_kem_sample_neon
  FASTP_ADR x4, Lkem_neon_sample
  add x7, x0, x3, lsl #1
  ldr q3, [x4, #48]
  ldr q0, [x4]
  ldr q2, [x4, #32]
  FASTP_ADR x5, Lkem_neon_kept
  add x2, x2, x2
  add x6, x0, #512
  mov x8, #144680345676153346
  ldr q1, [x4, #16]
  .p2align 4
Lfastpq_kem_sample_neon_more:
  ldur q19, [x1, #72]
  ldur q24, [x1, #24]
  ldur q7, [x1, #36]
  tbl v26.16b, {v7.16b}, v2.16b
  ldur q31, [x1, #48]
  ldur q23, [x1, #12]
  tbl v25.16b, {v19.16b}, v2.16b
  ldur q19, [x1]
  ldur q20, [x1, #60]
  tbl v6.16b, {v24.16b}, v2.16b
  add x1, x1, #84
  tbl v5.16b, {v23.16b}, v2.16b
  ushl v28.8h, v5.8h, v3.8h
  tbl v7.16b, {v31.16b}, v2.16b
  tbl v27.16b, {v20.16b}, v2.16b
  ushl v29.8h, v26.8h, v3.8h
  ushl v4.8h, v6.8h, v3.8h
  tbl v21.16b, {v19.16b}, v2.16b
  ushl v18.8h, v25.8h, v3.8h
  bic v4.8h, #240, lsl #8
  ushl v21.8h, v21.8h, v3.8h
  bic v21.8h, #240, lsl #8
  ushl v19.8h, v7.8h, v3.8h
  bic v29.8h, #240, lsl #8
  ushl v23.8h, v27.8h, v3.8h
  bic v18.8h, #240, lsl #8
  bic v28.8h, #240, lsl #8
  bic v23.8h, #240, lsl #8
  cmhi v31.8h, v0.8h, v4.8h
  bic v19.8h, #240, lsl #8
  cmhi v7.8h, v0.8h, v19.8h
  cmhi v6.8h, v0.8h, v18.8h
  cmhi v17.8h, v0.8h, v29.8h
  cmhi v24.8h, v0.8h, v21.8h
  cmhi v20.8h, v0.8h, v28.8h
  cmhi v26.8h, v0.8h, v23.8h
  uzp1 v20.16b, v24.16b, v20.16b
  uzp1 v24.16b, v31.16b, v17.16b
  uzp1 v31.16b, v6.16b, v6.16b
  uzp1 v30.16b, v7.16b, v26.16b
  and v17.16b, v30.16b, v1.16b
  and v25.16b, v31.16b, v1.16b
  addp v30.16b, v17.16b, v25.16b
  and v17.16b, v20.16b, v1.16b
  and v26.16b, v24.16b, v1.16b
  addp v16.16b, v17.16b, v26.16b
  addp v25.16b, v16.16b, v30.16b
  addp v6.16b, v25.16b, v25.16b
  fmov x9, d6
  ubfx x11, x9, #16, #8
  ubfx x17, x9, #0, #8
  ubfx x4, x9, #8, #8
  ldr q30, [x5, x11, lsl #4]
  ubfx x12, x9, #48, #8
  ldr q16, [x5, x17, lsl #4]
  ubfx x16, x9, #32, #8
  ubfx x15, x9, #40, #8
  ubfx x10, x9, #24, #8
  cnt v7.8b, v6.8b
  fmov x11, d7
  mul x17, x11, x8
  ldr q22, [x5, x12, lsl #4]
  ubfx x14, x17, #40, #8
  ldr q25, [x5, x15, lsl #4]
  ldr q7, [x5, x4, lsl #4]
  ubfx x3, x17, #16, #8
  ubfx x9, x17, #24, #8
  ubfx x13, x17, #32, #8
  ldr q6, [x5, x10, lsl #4]
  tbl v26.16b, {v4.16b}, v30.16b
  ubfx x11, x17, #0, #8
  ldr q31, [x5, x16, lsl #4]
  ubfx x12, x17, #48, #8
  tbl v20.16b, {v21.16b}, v16.16b
  str q20, [x7]
  tbl v24.16b, {v28.16b}, v7.16b
  str q24, [x7, x11]
/* the last three vectors go to the spare halfwords if the first four fill the polynomial */
  sub x10, x6, x9
  tbl v6.16b, {v29.16b}, v6.16b
  ubfx x17, x17, #8, #8
  tbl v7.16b, {v18.16b}, v22.16b
  str q26, [x7, x17]
  tbl v17.16b, {v19.16b}, v31.16b
  str q6, [x7, x3]
  cmp x7, x10
  csel x11, x7, x10, lo
  tbl v24.16b, {v23.16b}, v25.16b
  str q17, [x11, x9]
  str q24, [x11, x13]
  str q7, [x11, x14]
  add x7, x7, x12
  subs x2, x2, #1
  ccmp x7, x6, #2, ne
  b.lo Lfastpq_kem_sample_neon_more
  cmp x7, x6
  csel x7, x7, x6, lo
  sub x15, x7, x0
  ubfx x0, x15, #1, #16
  ret
FASTP_END fastpq_kem_sample_neon

FASTP_RODATA kem_neon
  .p2align 6, 0
Lkem_neon_noise2_factors:
  .short 0xfd51, 0xe596, 0x276, 0x1839, 0xfa68, 0xc8f1, 0x350, 0x209b
  .p2align 6, 0
Lkem_neon_noise2:
  .byte 0x0, 0x0, 0x0, 0x0, 0x1, 0x1, 0x1, 0x1, 0x2, 0x2, 0x2, 0x2, 0x3, 0x3, 0x3, 0x3, 0x0, 0x0, 0xfc, 0xfc, 0x0, 0x0, 0xfc, 0xfc, 0x0, 0x0, 0xfc, 0xfc, 0x0, 0x0, 0xfc, 0xfc, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0x0, 0x10, 0x0, 0x10, 0x0, 0x10, 0x0, 0x10, 0x0, 0x10, 0x0, 0x10, 0x0, 0x10, 0x0, 0x10
  .byte 0x0, 0x1, 0x1, 0x2, 0xff, 0x0, 0x0, 0x1, 0xff, 0x0, 0x0, 0x1, 0xfe, 0xff, 0xff, 0x0, 0x0, 0x0, 0x0, 0x0, 0xff, 0x0, 0x0, 0x0, 0xff, 0x0, 0x0, 0x0, 0xff, 0xff, 0xff, 0x0, 0x0, 0xc0, 0xc0, 0x81, 0x40, 0x0, 0x0, 0xc0, 0x40, 0x0, 0x0, 0xc0, 0x7f, 0x40, 0x40, 0x0, 0x0, 0xf9, 0xf9, 0x0, 0x6, 0x0, 0x0, 0xf9, 0x6, 0x0, 0x0, 0xf9, 0xff, 0x6, 0x6, 0x0
  .byte 0x0, 0x13, 0x13, 0x26, 0xed, 0x0, 0x0, 0x13, 0xed, 0x0, 0x0, 0x13, 0xda, 0xed, 0xed, 0x0, 0x0, 0xfd, 0xfd, 0xfa, 0x2, 0x0, 0x0, 0xfd, 0x2, 0x0, 0x0, 0xfd, 0x5, 0x2, 0x2, 0x0, 0x0, 0xd8, 0xd8, 0xb0, 0x28, 0x0, 0x0, 0xd8, 0x28, 0x0, 0x0, 0xd8, 0x50, 0x28, 0x28, 0x0, 0x0, 0xff, 0xff, 0xff, 0x0, 0x0, 0x0, 0xff, 0x0, 0x0, 0x0, 0xff, 0x0, 0x0, 0x0, 0x0
  .byte 0x1, 0xd, 0xff, 0xc, 0xbf, 0x4e, 0xa, 0x0, 0x0, 0xd, 0x0, 0x0, 0xdc, 0xd7, 0x9, 0x0
  .p2align 6, 0
Lkem_neon_noise3_factors:
  .short 0xfd51, 0xe596, 0x276, 0x1839, 0xfa68, 0xc8f1, 0x350, 0x209b
  .p2align 6, 0
Lkem_neon_noise3:
  .byte 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0xfd, 0xfe, 0xff, 0x0, 0x1, 0x2, 0x3, 0x0, 0xff, 0xff, 0xff, 0x0, 0x0, 0x0, 0x0, 0x0, 0xbf, 0x7f, 0x40, 0x0, 0xc0, 0x81, 0x41, 0x0, 0x5, 0xff, 0x6, 0x0, 0xf9, 0x0, 0xfa, 0x0, 0xc6, 0xda, 0xed, 0x0, 0x13, 0x26, 0x3a, 0x0, 0xfb, 0x5, 0x2, 0x0, 0xfd, 0xfa, 0x4, 0x0
  .byte 0x78, 0x50, 0x28, 0x0, 0xd8, 0xb0, 0x88, 0x0, 0x0, 0x0, 0x0, 0x0, 0xff, 0xff, 0xff, 0x0, 0x1, 0xd, 0xff, 0xc, 0xbf, 0x4e, 0xa, 0x0, 0x0, 0xd, 0x0, 0x0, 0xdc, 0xd7, 0x9, 0x0
  .p2align 6, 0
Lkem_neon_expand10_factors:
  .short 0xf9c0, 0xc27b, 0xfd13, 0xe333, 0xffd8, 0xfe76, 0xfd51, 0xe596, 0x276, 0x1839, 0xfa68, 0xc8f1, 0x350, 0x209b, 0x0, 0x0
  .p2align 6, 0
Lkem_neon_expand10:
  .byte 0x0, 0x1, 0x1, 0x2, 0x2, 0x3, 0x3, 0x4, 0x5, 0x6, 0x6, 0x7, 0x7, 0x8, 0x8, 0x9, 0x5, 0x0, 0x3, 0x0, 0x1, 0x0, 0xff, 0xff, 0x5, 0x0, 0x3, 0x0, 0x1, 0x0, 0xff, 0xff, 0xe0, 0x7f, 0xe0, 0x7f, 0xe0, 0x7f, 0xe0, 0x7f, 0xe0, 0x7f, 0xe0, 0x7f, 0xe0, 0x7f, 0xe0, 0x7f, 0x1, 0xd, 0xff, 0xc, 0xbf, 0x4e, 0xa, 0x0, 0x0, 0xd, 0x0, 0x0, 0xdc, 0xd7, 0x9, 0x0
  .byte 0x6, 0x7, 0x7, 0x8, 0x8, 0x9, 0x9, 0xa, 0xb, 0xc, 0xc, 0xd, 0xd, 0xe, 0xe, 0xf
  .p2align 6, 0
Lkem_neon_expand11_factors:
  .short 0xf9c0, 0xc27b, 0xfd13, 0xe333, 0xffd8, 0xfe76, 0xfd51, 0xe596, 0x276, 0x1839, 0xfa68, 0xc8f1, 0x350, 0x209b, 0x0, 0x0
  .p2align 6, 0
Lkem_neon_expand11:
  .byte 0x0, 0x1, 0x1, 0x2, 0x2, 0x3, 0x4, 0x5, 0x5, 0x6, 0x6, 0x7, 0x8, 0x9, 0x9, 0xa, 0x4, 0x0, 0x1, 0x0, 0xfe, 0xff, 0x3, 0x0, 0x0, 0x0, 0xfd, 0xff, 0x2, 0x0, 0xff, 0xff, 0x1, 0x2, 0x2, 0x3, 0x3, 0x4, 0x5, 0x6, 0x6, 0x7, 0x7, 0x8, 0x9, 0xa, 0xa, 0xb, 0xc, 0x0, 0x9, 0x0, 0x6, 0x0, 0xb, 0x0, 0x8, 0x0, 0x5, 0x0, 0xa, 0x0, 0x7, 0x0
  .byte 0xf0, 0x7f, 0xf0, 0x7f, 0xf0, 0x7f, 0xf0, 0x7f, 0xf0, 0x7f, 0xf0, 0x7f, 0xf0, 0x7f, 0xf0, 0x7f, 0x1, 0xd, 0xff, 0xc, 0xbf, 0x4e, 0xa, 0x0, 0x0, 0xd, 0x0, 0x0, 0xdc, 0xd7, 0x9, 0x0, 0x5, 0x6, 0x6, 0x7, 0x7, 0x8, 0x9, 0xa, 0xa, 0xb, 0xb, 0xc, 0xd, 0xe, 0xe, 0xf, 0x6, 0x7, 0x7, 0x8, 0x8, 0x9, 0xa, 0xb, 0xb, 0xc, 0xc, 0xd, 0xe, 0xf, 0xf, 0xf
  .p2align 6, 0
Lkem_neon_to_order_factors:
  .short 0x426, 0x28d5, 0xfa7e, 0xc9c9, 0x128, 0xb62, 0xfc8e, 0xde16, 0x53b, 0x337c, 0x5c4, 0x38c1, 0x0, 0x0, 0x0, 0x0, 0x121, 0x121, 0x121, 0x121, 0x14b, 0x14b, 0x14b, 0x14b, 0xb1d, 0xb1d, 0xb1d, 0xb1d, 0xcba, 0xcba, 0xcba, 0xcba
  .short 0xffb4, 0xffb4, 0xffb4, 0xffb4, 0xf9db, 0xf9db, 0xf9db, 0xf9db, 0xfd14, 0xfd14, 0xfd14, 0xfd14, 0xc385, 0xc385, 0xc385, 0xc385, 0x4ad, 0x4ad, 0x4ad, 0x4ad, 0xfbff, 0xfbff, 0xfbff, 0xfbff, 0x2e06, 0x2e06, 0x2e06, 0x2e06, 0xd897, 0xd897, 0xd897, 0xd897
  .short 0xfbe4, 0xfbe4, 0xfbe4, 0xfbe4, 0xfb06, 0xfb06, 0xfb06, 0xfb06, 0xd78d, 0xd78d, 0xd78d, 0xd78d, 0xcf04, 0xcf04, 0xcf04, 0xcf04, 0x11, 0x11, 0xfdc8, 0xfdc8, 0x247, 0x247, 0xfd58, 0xfd58, 0xa7, 0xa7, 0xea29, 0xea29, 0x166b, 0x166b, 0xe5db, 0xe5db
  .short 0x665, 0x665, 0x2d3, 0x2d3, 0xfbef, 0xfbef, 0x44c, 0x44c, 0x3ef1, 0x3ef1, 0x1bcd, 0x1bcd, 0xd7f9, 0xd7f9, 0x2a4c, 0x2a4c, 0x581, 0x581, 0xfd65, 0xfd65, 0xffd0, 0xffd0, 0xe9, 0xe9, 0x362d, 0x362d, 0xe65b, 0xe65b, 0xfe28, 0xfe28, 0x8f5, 0x8f5
  .short 0x2f4, 0x2f4, 0xfb6b, 0xfb6b, 0xfec6, 0xfec6, 0xfee9, 0xfee9, 0x1d11, 0x1d11, 0xd2e6, 0xd2e6, 0xf3ed, 0xf3ed, 0xf546, 0xf546, 0xc1, 0x76c, 0x31d, 0x1ea5, 0xfee5, 0xf51e, 0x38, 0x227, 0xfbbf, 0xd621, 0x535, 0x3341, 0x0, 0x0, 0x0, 0x0
  .short 0x28a, 0x28a, 0x28a, 0x28a, 0xfab8, 0xfab8, 0xfab8, 0xfab8, 0x18fe, 0x18fe, 0x18fe, 0x18fe, 0xcc04, 0xcc04, 0xcc04, 0xcc04, 0xfcd0, 0xfcd0, 0xfcd0, 0xfcd0, 0x278, 0x278, 0x278, 0x278, 0xe0a0, 0xe0a0, 0xe0a0, 0xe0a0, 0x184d, 0x184d, 0x184d, 0x184d
  .short 0xfe30, 0xfe30, 0xfe30, 0xfe30, 0x21, 0x21, 0x21, 0x21, 0xee29, 0xee29, 0xee29, 0xee29, 0x145, 0x145, 0x145, 0x145, 0x528, 0x528, 0x528, 0x528, 0xfa7a, 0xfa7a, 0xfa7a, 0xfa7a, 0x32c1, 0x32c1, 0x32c1, 0x32c1, 0xc9a2, 0xc9a2, 0xc9a2, 0xc9a2
  .short 0xf9a6, 0xf9a6, 0x673, 0x673, 0xfde4, 0xfde4, 0xf9fc, 0xf9fc, 0xc17b, 0xc17b, 0x3f7b, 0x3f7b, 0xeb3d, 0xeb3d, 0xc4c9, 0xc4c9, 0xfa36, 0xfa36, 0x3b8, 0x3b8, 0x5b5, 0x5b5, 0xfd7e, 0xfd7e, 0xc704, 0xc704, 0x249b, 0x249b, 0x382d, 0x382d, 0xe751, 0xe751
  .short 0x3ab, 0x3ab, 0xfc03, 0xfc03, 0xfc84, 0xfc84, 0xfc53, 0xfc53, 0x241b, 0x241b, 0xd8be, 0xd8be, 0xddb4, 0xddb4, 0xdbd2, 0xdbd2, 0x2dd, 0x2dd, 0xfc20, 0xfc20, 0x10c, 0x10c, 0x281, 0x281, 0x1c2f, 0x1c2f, 0xd9dc, 0xd9dc, 0xa4e, 0xa4e, 0x18a5, 0x18a5
  .short 0xfde1, 0xeb1f, 0xffbb, 0xfd59, 0x592, 0x36d4, 0xfb2d, 0xd084, 0x217, 0x1492, 0xfe41, 0xeed0, 0x0, 0x0, 0x0, 0x0, 0xfc0e, 0xfc0e, 0xfc0e, 0xfc0e, 0x59b, 0x59b, 0x59b, 0x59b, 0xd92a, 0xd92a, 0xd92a, 0xd92a, 0x372d, 0x372d, 0x372d, 0x372d
  .short 0x327, 0x327, 0x327, 0x327, 0x1c4, 0x1c4, 0x1c4, 0x1c4, 0x1f07, 0x1f07, 0x1f07, 0x1f07, 0x1161, 0x1161, 0x1161, 0x1161, 0x59e, 0x59e, 0x59e, 0x59e, 0xfe33, 0xfe33, 0xfe33, 0xfe33, 0x374b, 0x374b, 0x374b, 0x374b, 0xee46, 0xee46, 0xee46, 0xee46
  .short 0x5fe, 0x5fe, 0x5fe, 0x5fe, 0xfc61, 0xfc61, 0xfc61, 0xfc61, 0x3afb, 0x3afb, 0x3afb, 0x3afb, 0xdc5b, 0xdc5b, 0xdc5b, 0xdc5b, 0x630, 0x630, 0xfbf9, 0xfbf9, 0xfaf4, 0xfaf4, 0xff93, 0xff93, 0x3ce8, 0x3ce8, 0xd85c, 0xd85c, 0xce53, 0xce53, 0xfbcf, 0xfbcf
  .short 0x177, 0x177, 0xfcf4, 0xfcf4, 0xfb29, 0xfb29, 0x66d, 0x66d, 0xe6b, 0xe6b, 0xe202, 0xe202, 0xd05c, 0xd05c, 0x3f40, 0x3f40, 0x427, 0x427, 0x13f, 0x13f, 0xfdd4, 0xfdd4, 0x2f5, 0x2f5, 0x28df, 0x28df, 0xc44, 0xc44, 0xea9f, 0xea9f, 0x1d1b, 0x1d1b
  .short 0xfb32, 0xfb32, 0x231, 0x231, 0xfca1, 0xfca1, 0xfd21, 0xfd21, 0xd0b5, 0xd0b5, 0x1592, 0x1592, 0xded1, 0xded1, 0xe3bd, 0xe3bd, 0x239, 0x15e1, 0xf9d1, 0xc322, 0xfc58, 0xdc03, 0xfe3e, 0xeeb3, 0xfab5, 0xcbe6, 0x335, 0x1f91, 0x0, 0x0, 0x0, 0x0
  .short 0xfd56, 0xfd56, 0xfd56, 0xfd56, 0xfd38, 0xfd38, 0xfd38, 0xfd38, 0xe5c7, 0xe5c7, 0xe5c7, 0xe5c7, 0xe4a0, 0xe4a0, 0xe4a0, 0xe4a0, 0x5c9, 0x5c9, 0x5c9, 0x5c9, 0x288, 0x288, 0x288, 0x288, 0x38f2, 0x38f2, 0x38f2, 0x38f2, 0x18ea, 0x18ea, 0x18ea, 0x18ea
  .short 0xfca9, 0xfca9, 0xfca9, 0xfca9, 0xff25, 0xff25, 0xff25, 0xff25, 0xdf20, 0xdf20, 0xdf20, 0xdf20, 0xf794, 0xf794, 0xf794, 0xf794, 0x4cb, 0x4cb, 0x4cb, 0x4cb, 0x38e, 0x38e, 0x38e, 0x38e, 0x2f2e, 0x2f2e, 0x2f2e, 0x2f2e, 0x22fd, 0x22fd, 0x22fd, 0x22fd
  .short 0xfdf3, 0xfdf3, 0x444, 0x444, 0x193, 0x193, 0x402, 0x402, 0xebd0, 0xebd0, 0x29fd, 0x29fd, 0xf7f, 0xf7f, 0x2773, 0x2773, 0x477, 0x477, 0xfb65, 0xfb65, 0xfdd6, 0xfdd6, 0x376, 0x376, 0x2bf3, 0x2bf3, 0xd2ab, 0xd2ab, 0xeab3, 0xeab3, 0x2211, 0x2211
  .short 0xf9b9, 0xf9b9, 0x4bc, 0x4bc, 0xfa51, 0xfa51, 0x405, 0x405, 0xc236, 0xc236, 0x2e9a, 0x2e9a, 0xc80e, 0xc80e, 0x2791, 0x2791, 0xfb3d, 0xfb3d, 0xfe76, 0xfe76, 0x375, 0x375, 0xfb69, 0xfb69, 0xd121, 0xd121, 0xf0da, 0xf0da, 0x2207, 0x2207, 0xd2d2, 0xd2d2
  .p2align 6, 0
Lkem_neon_to_order:
  .byte 0x1, 0xd, 0xff, 0xc, 0xbf, 0x4e, 0xa, 0x0, 0x0, 0xd, 0x0, 0x0, 0xdc, 0xd7, 0x9, 0x0
  .p2align 6, 0
Lkem_neon_to_factor_factors:
  .short 0x426, 0x28d5, 0xfa7e, 0xc9c9, 0x128, 0xb62, 0xfc8e, 0xde16, 0x53b, 0x337c, 0x5c4, 0x38c1, 0x0, 0x0, 0x0, 0x0, 0x121, 0x121, 0x121, 0x121, 0x14b, 0x14b, 0x14b, 0x14b, 0xb1d, 0xb1d, 0xb1d, 0xb1d, 0xcba, 0xcba, 0xcba, 0xcba
  .short 0xffb4, 0xffb4, 0xffb4, 0xffb4, 0xf9db, 0xf9db, 0xf9db, 0xf9db, 0xfd14, 0xfd14, 0xfd14, 0xfd14, 0xc385, 0xc385, 0xc385, 0xc385, 0x4ad, 0x4ad, 0x4ad, 0x4ad, 0xfbff, 0xfbff, 0xfbff, 0xfbff, 0x2e06, 0x2e06, 0x2e06, 0x2e06, 0xd897, 0xd897, 0xd897, 0xd897
  .short 0xfbe4, 0xfbe4, 0xfbe4, 0xfbe4, 0xfb06, 0xfb06, 0xfb06, 0xfb06, 0xd78d, 0xd78d, 0xd78d, 0xd78d, 0xcf04, 0xcf04, 0xcf04, 0xcf04, 0x11, 0x11, 0xfdc8, 0xfdc8, 0x247, 0x247, 0xfd58, 0xfd58, 0xa7, 0xa7, 0xea29, 0xea29, 0x166b, 0x166b, 0xe5db, 0xe5db
  .short 0x665, 0x665, 0x2d3, 0x2d3, 0xfbef, 0xfbef, 0x44c, 0x44c, 0x3ef1, 0x3ef1, 0x1bcd, 0x1bcd, 0xd7f9, 0xd7f9, 0x2a4c, 0x2a4c, 0x581, 0x581, 0xfd65, 0xfd65, 0xffd0, 0xffd0, 0xe9, 0xe9, 0x362d, 0x362d, 0xe65b, 0xe65b, 0xfe28, 0xfe28, 0x8f5, 0x8f5
  .short 0x2f4, 0x2f4, 0xfb6b, 0xfb6b, 0xfec6, 0xfec6, 0xfee9, 0xfee9, 0x1d11, 0x1d11, 0xd2e6, 0xd2e6, 0xf3ed, 0xf3ed, 0xf546, 0xf546, 0x11, 0xffef, 0xfdc8, 0x238, 0x247, 0xfdb9, 0xfd58, 0x2a8, 0xa7, 0xff59, 0xea29, 0x15d7, 0x166b, 0xe995, 0xe5db, 0x1a25
  .short 0x665, 0xf99b, 0x2d3, 0xfd2d, 0xfbef, 0x411, 0x44c, 0xfbb4, 0x3ef1, 0xc10f, 0x1bcd, 0xe433, 0xd7f9, 0x2807, 0x2a4c, 0xd5b4, 0x581, 0xfa7f, 0xfd65, 0x29b, 0xffd0, 0x30, 0xe9, 0xff17, 0x362d, 0xc9d3, 0xe65b, 0x19a5, 0xfe28, 0x1d8, 0x8f5, 0xf70b
  .short 0x2f4, 0xfd0c, 0xfb6b, 0x495, 0xfec6, 0x13a, 0xfee9, 0x117, 0x1d11, 0xe2ef, 0xd2e6, 0x2d1a, 0xf3ed, 0xc13, 0xf546, 0xaba, 0xc1, 0x76c, 0x31d, 0x1ea5, 0xfee5, 0xf51e, 0x38, 0x227, 0xfbbf, 0xd621, 0x535, 0x3341, 0x0, 0x0, 0x0, 0x0
  .short 0x28a, 0x28a, 0x28a, 0x28a, 0xfab8, 0xfab8, 0xfab8, 0xfab8, 0x18fe, 0x18fe, 0x18fe, 0x18fe, 0xcc04, 0xcc04, 0xcc04, 0xcc04, 0xfcd0, 0xfcd0, 0xfcd0, 0xfcd0, 0x278, 0x278, 0x278, 0x278, 0xe0a0, 0xe0a0, 0xe0a0, 0xe0a0, 0x184d, 0x184d, 0x184d, 0x184d
  .short 0xfe30, 0xfe30, 0xfe30, 0xfe30, 0x21, 0x21, 0x21, 0x21, 0xee29, 0xee29, 0xee29, 0xee29, 0x145, 0x145, 0x145, 0x145, 0x528, 0x528, 0x528, 0x528, 0xfa7a, 0xfa7a, 0xfa7a, 0xfa7a, 0x32c1, 0x32c1, 0x32c1, 0x32c1, 0xc9a2, 0xc9a2, 0xc9a2, 0xc9a2
  .short 0xf9a6, 0xf9a6, 0x673, 0x673, 0xfde4, 0xfde4, 0xf9fc, 0xf9fc, 0xc17b, 0xc17b, 0x3f7b, 0x3f7b, 0xeb3d, 0xeb3d, 0xc4c9, 0xc4c9, 0xfa36, 0xfa36, 0x3b8, 0x3b8, 0x5b5, 0x5b5, 0xfd7e, 0xfd7e, 0xc704, 0xc704, 0x249b, 0x249b, 0x382d, 0x382d, 0xe751, 0xe751
  .short 0x3ab, 0x3ab, 0xfc03, 0xfc03, 0xfc84, 0xfc84, 0xfc53, 0xfc53, 0x241b, 0x241b, 0xd8be, 0xd8be, 0xddb4, 0xddb4, 0xdbd2, 0xdbd2, 0x2dd, 0x2dd, 0xfc20, 0xfc20, 0x10c, 0x10c, 0x281, 0x281, 0x1c2f, 0x1c2f, 0xd9dc, 0xd9dc, 0xa4e, 0xa4e, 0x18a5, 0x18a5
  .short 0xf9a6, 0x65a, 0x673, 0xf98d, 0xfde4, 0x21c, 0xf9fc, 0x604, 0xc17b, 0x3e85, 0x3f7b, 0xc085, 0xeb3d, 0x14c3, 0xc4c9, 0x3b37, 0xfa36, 0x5ca, 0x3b8, 0xfc48, 0x5b5, 0xfa4b, 0xfd7e, 0x282, 0xc704, 0x38fc, 0x249b, 0xdb65, 0x382d, 0xc7d3, 0xe751, 0x18af
  .short 0x3ab, 0xfc55, 0xfc03, 0x3fd, 0xfc84, 0x37c, 0xfc53, 0x3ad, 0x241b, 0xdbe5, 0xd8be, 0x2742, 0xddb4, 0x224c, 0xdbd2, 0x242e, 0x2dd, 0xfd23, 0xfc20, 0x3e0, 0x10c, 0xfef4, 0x281, 0xfd7f, 0x1c2f, 0xe3d1, 0xd9dc, 0x2624, 0xa4e, 0xf5b2, 0x18a5, 0xe75b
  .short 0xfde1, 0xeb1f, 0xffbb, 0xfd59, 0x592, 0x36d4, 0xfb2d, 0xd084, 0x217, 0x1492, 0xfe41, 0xeed0, 0x0, 0x0, 0x0, 0x0, 0xfc0e, 0xfc0e, 0xfc0e, 0xfc0e, 0x59b, 0x59b, 0x59b, 0x59b, 0xd92a, 0xd92a, 0xd92a, 0xd92a, 0x372d, 0x372d, 0x372d, 0x372d
  .short 0x327, 0x327, 0x327, 0x327, 0x1c4, 0x1c4, 0x1c4, 0x1c4, 0x1f07, 0x1f07, 0x1f07, 0x1f07, 0x1161, 0x1161, 0x1161, 0x1161, 0x59e, 0x59e, 0x59e, 0x59e, 0xfe33, 0xfe33, 0xfe33, 0xfe33, 0x374b, 0x374b, 0x374b, 0x374b, 0xee46, 0xee46, 0xee46, 0xee46
  .short 0x5fe, 0x5fe, 0x5fe, 0x5fe, 0xfc61, 0xfc61, 0xfc61, 0xfc61, 0x3afb, 0x3afb, 0x3afb, 0x3afb, 0xdc5b, 0xdc5b, 0xdc5b, 0xdc5b, 0x630, 0x630, 0xfbf9, 0xfbf9, 0xfaf4, 0xfaf4, 0xff93, 0xff93, 0x3ce8, 0x3ce8, 0xd85c, 0xd85c, 0xce53, 0xce53, 0xfbcf, 0xfbcf
  .short 0x177, 0x177, 0xfcf4, 0xfcf4, 0xfb29, 0xfb29, 0x66d, 0x66d, 0xe6b, 0xe6b, 0xe202, 0xe202, 0xd05c, 0xd05c, 0x3f40, 0x3f40, 0x427, 0x427, 0x13f, 0x13f, 0xfdd4, 0xfdd4, 0x2f5, 0x2f5, 0x28df, 0x28df, 0xc44, 0xc44, 0xea9f, 0xea9f, 0x1d1b, 0x1d1b
  .short 0xfb32, 0xfb32, 0x231, 0x231, 0xfca1, 0xfca1, 0xfd21, 0xfd21, 0xd0b5, 0xd0b5, 0x1592, 0x1592, 0xded1, 0xded1, 0xe3bd, 0xe3bd, 0x630, 0xf9d0, 0xfbf9, 0x407, 0xfaf4, 0x50c, 0xff93, 0x6d, 0x3ce8, 0xc318, 0xd85c, 0x27a4, 0xce53, 0x31ad, 0xfbcf, 0x431
  .short 0x177, 0xfe89, 0xfcf4, 0x30c, 0xfb29, 0x4d7, 0x66d, 0xf993, 0xe6b, 0xf195, 0xe202, 0x1dfe, 0xd05c, 0x2fa4, 0x3f40, 0xc0c0, 0x427, 0xfbd9, 0x13f, 0xfec1, 0xfdd4, 0x22c, 0x2f5, 0xfd0b, 0x28df, 0xd721, 0xc44, 0xf3bc, 0xea9f, 0x1561, 0x1d1b, 0xe2e5
  .short 0xfb32, 0x4ce, 0x231, 0xfdcf, 0xfca1, 0x35f, 0xfd21, 0x2df, 0xd0b5, 0x2f4b, 0x1592, 0xea6e, 0xded1, 0x212f, 0xe3bd, 0x1c43, 0x239, 0x15e1, 0xf9d1, 0xc322, 0xfc58, 0xdc03, 0xfe3e, 0xeeb3, 0xfab5, 0xcbe6, 0x335, 0x1f91, 0x0, 0x0, 0x0, 0x0
  .short 0xfd56, 0xfd56, 0xfd56, 0xfd56, 0xfd38, 0xfd38, 0xfd38, 0xfd38, 0xe5c7, 0xe5c7, 0xe5c7, 0xe5c7, 0xe4a0, 0xe4a0, 0xe4a0, 0xe4a0, 0x5c9, 0x5c9, 0x5c9, 0x5c9, 0x288, 0x288, 0x288, 0x288, 0x38f2, 0x38f2, 0x38f2, 0x38f2, 0x18ea, 0x18ea, 0x18ea, 0x18ea
  .short 0xfca9, 0xfca9, 0xfca9, 0xfca9, 0xff25, 0xff25, 0xff25, 0xff25, 0xdf20, 0xdf20, 0xdf20, 0xdf20, 0xf794, 0xf794, 0xf794, 0xf794, 0x4cb, 0x4cb, 0x4cb, 0x4cb, 0x38e, 0x38e, 0x38e, 0x38e, 0x2f2e, 0x2f2e, 0x2f2e, 0x2f2e, 0x22fd, 0x22fd, 0x22fd, 0x22fd
  .short 0xfdf3, 0xfdf3, 0x444, 0x444, 0x193, 0x193, 0x402, 0x402, 0xebd0, 0xebd0, 0x29fd, 0x29fd, 0xf7f, 0xf7f, 0x2773, 0x2773, 0x477, 0x477, 0xfb65, 0xfb65, 0xfdd6, 0xfdd6, 0x376, 0x376, 0x2bf3, 0x2bf3, 0xd2ab, 0xd2ab, 0xeab3, 0xeab3, 0x2211, 0x2211
  .short 0xf9b9, 0xf9b9, 0x4bc, 0x4bc, 0xfa51, 0xfa51, 0x405, 0x405, 0xc236, 0xc236, 0x2e9a, 0x2e9a, 0xc80e, 0xc80e, 0x2791, 0x2791, 0xfb3d, 0xfb3d, 0xfe76, 0xfe76, 0x375, 0x375, 0xfb69, 0xfb69, 0xd121, 0xd121, 0xf0da, 0xf0da, 0x2207, 0x2207, 0xd2d2, 0xd2d2
  .short 0xfdf3, 0x20d, 0x444, 0xfbbc, 0x193, 0xfe6d, 0x402, 0xfbfe, 0xebd0, 0x1430, 0x29fd, 0xd603, 0xf7f, 0xf081, 0x2773, 0xd88d, 0x477, 0xfb89, 0xfb65, 0x49b, 0xfdd6, 0x22a, 0x376, 0xfc8a, 0x2bf3, 0xd40d, 0xd2ab, 0x2d55, 0xeab3, 0x154d, 0x2211, 0xddef
  .short 0xf9b9, 0x647, 0x4bc, 0xfb44, 0xfa51, 0x5af, 0x405, 0xfbfb, 0xc236, 0x3dca, 0x2e9a, 0xd166, 0xc80e, 0x37f2, 0x2791, 0xd86f, 0xfb3d, 0x4c3, 0xfe76, 0x18a, 0x375, 0xfc8b, 0xfb69, 0x497, 0xd121, 0x2edf, 0xf0da, 0xf26, 0x2207, 0xddf9, 0xd2d2, 0x2d2e
  .p2align 6, 0
Lkem_neon_to_factor:
  .byte 0x1, 0xd, 0xff, 0xc, 0xbf, 0x4e, 0xa, 0x0, 0x0, 0xd, 0x0, 0x0, 0xdc, 0xd7, 0x9, 0x0
  .p2align 6, 0
Lkem_neon_prepare_factors:
  .short 0x11, 0xffef, 0xfdc8, 0x238, 0x247, 0xfdb9, 0xfd58, 0x2a8, 0xa7, 0xff59, 0xea29, 0x15d7, 0x166b, 0xe995, 0xe5db, 0x1a25, 0x665, 0xf99b, 0x2d3, 0xfd2d, 0xfbef, 0x411, 0x44c, 0xfbb4, 0x3ef1, 0xc10f, 0x1bcd, 0xe433, 0xd7f9, 0x2807, 0x2a4c, 0xd5b4
  .short 0x581, 0xfa7f, 0xfd65, 0x29b, 0xffd0, 0x30, 0xe9, 0xff17, 0x362d, 0xc9d3, 0xe65b, 0x19a5, 0xfe28, 0x1d8, 0x8f5, 0xf70b, 0x2f4, 0xfd0c, 0xfb6b, 0x495, 0xfec6, 0x13a, 0xfee9, 0x117, 0x1d11, 0xe2ef, 0xd2e6, 0x2d1a, 0xf3ed, 0xc13, 0xf546, 0xaba
  .short 0xf9a6, 0x65a, 0x673, 0xf98d, 0xfde4, 0x21c, 0xf9fc, 0x604, 0xc17b, 0x3e85, 0x3f7b, 0xc085, 0xeb3d, 0x14c3, 0xc4c9, 0x3b37, 0xfa36, 0x5ca, 0x3b8, 0xfc48, 0x5b5, 0xfa4b, 0xfd7e, 0x282, 0xc704, 0x38fc, 0x249b, 0xdb65, 0x382d, 0xc7d3, 0xe751, 0x18af
  .short 0x3ab, 0xfc55, 0xfc03, 0x3fd, 0xfc84, 0x37c, 0xfc53, 0x3ad, 0x241b, 0xdbe5, 0xd8be, 0x2742, 0xddb4, 0x224c, 0xdbd2, 0x242e, 0x2dd, 0xfd23, 0xfc20, 0x3e0, 0x10c, 0xfef4, 0x281, 0xfd7f, 0x1c2f, 0xe3d1, 0xd9dc, 0x2624, 0xa4e, 0xf5b2, 0x18a5, 0xe75b
  .short 0x630, 0xf9d0, 0xfbf9, 0x407, 0xfaf4, 0x50c, 0xff93, 0x6d, 0x3ce8, 0xc318, 0xd85c, 0x27a4, 0xce53, 0x31ad, 0xfbcf, 0x431, 0x177, 0xfe89, 0xfcf4, 0x30c, 0xfb29, 0x4d7, 0x66d, 0xf993, 0xe6b, 0xf195, 0xe202, 0x1dfe, 0xd05c, 0x2fa4, 0x3f40, 0xc0c0
  .short 0x427, 0xfbd9, 0x13f, 0xfec1, 0xfdd4, 0x22c, 0x2f5, 0xfd0b, 0x28df, 0xd721, 0xc44, 0xf3bc, 0xea9f, 0x1561, 0x1d1b, 0xe2e5, 0xfb32, 0x4ce, 0x231, 0xfdcf, 0xfca1, 0x35f, 0xfd21, 0x2df, 0xd0b5, 0x2f4b, 0x1592, 0xea6e, 0xded1, 0x212f, 0xe3bd, 0x1c43
  .short 0xfdf3, 0x20d, 0x444, 0xfbbc, 0x193, 0xfe6d, 0x402, 0xfbfe, 0xebd0, 0x1430, 0x29fd, 0xd603, 0xf7f, 0xf081, 0x2773, 0xd88d, 0x477, 0xfb89, 0xfb65, 0x49b, 0xfdd6, 0x22a, 0x376, 0xfc8a, 0x2bf3, 0xd40d, 0xd2ab, 0x2d55, 0xeab3, 0x154d, 0x2211, 0xddef
  .short 0xf9b9, 0x647, 0x4bc, 0xfb44, 0xfa51, 0x5af, 0x405, 0xfbfb, 0xc236, 0x3dca, 0x2e9a, 0xd166, 0xc80e, 0x37f2, 0x2791, 0xd86f, 0xfb3d, 0x4c3, 0xfe76, 0x18a, 0x375, 0xfc8b, 0xfb69, 0x497, 0xd121, 0x2edf, 0xf0da, 0xf26, 0x2207, 0xddf9, 0xd2d2, 0x2d2e
  .p2align 6, 0
Lkem_neon_prepare:
  .byte 0x1, 0xd, 0xff, 0xc, 0xbf, 0x4e, 0xa, 0x0, 0x0, 0xd, 0x0, 0x0, 0xdc, 0xd7, 0x9, 0x0
  .p2align 6, 0
Lkem_neon_row2_factors:
  .short 0x1, 0x1, 0x1, 0x1, 0x640, 0x640, 0x640, 0x640, 0xa, 0xa, 0xa, 0xa, 0x3d85, 0x3d85, 0x3d85, 0x3d85, 0x1, 0x1, 0x28, 0x28, 0x640, 0x640, 0x2ed, 0x2ed, 0xa, 0xa, 0x18a, 0x18a, 0x3d85, 0x3d85, 0x1ccd, 0x1ccd
  .short 0x1, 0x1, 0xfcb0, 0xfcb0, 0x28, 0x28, 0xfd8a, 0xfd8a, 0xa, 0xa, 0xdf65, 0xdf65, 0x18a, 0x18a, 0xe7c7, 0xe7c7, 0x640, 0x640, 0x598, 0x598, 0x2ed, 0x2ed, 0x2af, 0x2af, 0x3d85, 0x3d85, 0x370f, 0x370f, 0x1ccd, 0x1ccd, 0x1a6a, 0x1a6a
  .p2align 6, 0
Lkem_neon_row2:
  .byte 0x1, 0xd, 0xff, 0xc, 0xbf, 0x4e, 0xa, 0x0, 0x0, 0xd, 0x0, 0x0, 0xdc, 0xd7, 0x9, 0x0
  .p2align 6, 0
Lkem_neon_row3_factors:
  .short 0x1, 0x1, 0x1, 0x1, 0x640, 0x640, 0x640, 0x640, 0xa, 0xa, 0xa, 0xa, 0x3d85, 0x3d85, 0x3d85, 0x3d85, 0x1, 0x1, 0x28, 0x28, 0x640, 0x640, 0x2ed, 0x2ed, 0xa, 0xa, 0x18a, 0x18a, 0x3d85, 0x3d85, 0x1ccd, 0x1ccd
  .short 0x1, 0x1, 0xfcb0, 0xfcb0, 0x28, 0x28, 0xfd8a, 0xfd8a, 0xa, 0xa, 0xdf65, 0xdf65, 0x18a, 0x18a, 0xe7c7, 0xe7c7, 0x640, 0x640, 0x598, 0x598, 0x2ed, 0x2ed, 0x2af, 0x2af, 0x3d85, 0x3d85, 0x370f, 0x370f, 0x1ccd, 0x1ccd, 0x1a6a, 0x1a6a
  .p2align 6, 0
Lkem_neon_row3:
  .byte 0x1, 0xd, 0xff, 0xc, 0xbf, 0x4e, 0xa, 0x0, 0x0, 0xd, 0x0, 0x0, 0xdc, 0xd7, 0x9, 0x0
  .p2align 6, 0
Lkem_neon_row4_factors:
  .short 0x1, 0x1, 0x1, 0x1, 0x640, 0x640, 0x640, 0x640, 0xa, 0xa, 0xa, 0xa, 0x3d85, 0x3d85, 0x3d85, 0x3d85, 0x1, 0x1, 0x28, 0x28, 0x640, 0x640, 0x2ed, 0x2ed, 0xa, 0xa, 0x18a, 0x18a, 0x3d85, 0x3d85, 0x1ccd, 0x1ccd
  .short 0x1, 0x1, 0xfcb0, 0xfcb0, 0x28, 0x28, 0xfd8a, 0xfd8a, 0xa, 0xa, 0xdf65, 0xdf65, 0x18a, 0x18a, 0xe7c7, 0xe7c7, 0x640, 0x640, 0x598, 0x598, 0x2ed, 0x2ed, 0x2af, 0x2af, 0x3d85, 0x3d85, 0x370f, 0x370f, 0x1ccd, 0x1ccd, 0x1a6a, 0x1a6a
  .p2align 6, 0
Lkem_neon_row4:
  .byte 0x1, 0xd, 0xff, 0xc, 0xbf, 0x4e, 0xa, 0x0, 0x0, 0xd, 0x0, 0x0, 0xdc, 0xd7, 0x9, 0x0
  .p2align 6, 0
Lkem_neon_middle_factors:
  .short 0x1, 0x1, 0x62f, 0x62f, 0xfcb0, 0xfcb0, 0xfce3, 0xfce3, 0xa, 0xa, 0x3cde, 0x3cde, 0xdf65, 0xdf65, 0xe15b, 0xe15b, 0x1, 0x1, 0xfccb, 0xfccb, 0x62f, 0x62f, 0xfacb, 0xfacb, 0xa, 0xa, 0xe06f, 0xe06f, 0x3cde, 0x3cde, 0xccbf, 0xccbf
  .short 0x640, 0x640, 0x54b, 0x54b, 0xfdc7, 0xfdc7, 0x441, 0x441, 0x3d85, 0x3d85, 0x341a, 0x341a, 0xea1f, 0xea1f, 0x29df, 0x29df, 0x1, 0x1, 0xfc72, 0xfc72, 0xfccb, 0xfccb, 0x586, 0x586, 0xa, 0xa, 0xdd03, 0xdd03, 0xe06f, 0xe06f, 0x365e, 0x365e
  .short 0x28, 0x28, 0xdb, 0xdb, 0x1c2, 0x1c2, 0xffdf, 0xffdf, 0x18a, 0x18a, 0x86c, 0x86c, 0x114d, 0x114d, 0xfebb, 0xfebb, 0x640, 0x640, 0xfb35, 0xfb35, 0x54b, 0x54b, 0xfad8, 0xfad8, 0x3d85, 0x3d85, 0xd0d2, 0xd0d2, 0x341a, 0x341a, 0xcd3f, 0xcd3f
  .short 0x2ed, 0x2ed, 0x357, 0x357, 0x3a8, 0x3a8, 0x1d0, 0x1d0, 0x1ccd, 0x1ccd, 0x20e0, 0x20e0, 0x23fd, 0x23fd, 0x11d7, 0x11d7, 0x28, 0x28, 0x45, 0x45, 0xfd8a, 0xfd8a, 0x582, 0x582, 0x18a, 0x18a, 0x2a7, 0x2a7, 0xe7c7, 0xe7c7, 0x3637, 0x3637
  .short 0xfcb0, 0xfcb0, 0x1bf, 0x1bf, 0xfce3, 0xfce3, 0xfa3c, 0xfa3c, 0xdf65, 0xdf65, 0x1130, 0x1130, 0xe15b, 0xe15b, 0xc73f, 0xc73f, 0x598, 0x598, 0xfde9, 0xfde9, 0xff3f, 0xff3f, 0xfac5, 0xfac5, 0x370f, 0x370f, 0xeb6e, 0xeb6e, 0xf894, 0xf894, 0xcc84, 0xcc84
  .short 0x62f, 0x62f, 0x39f, 0x39f, 0xfacb, 0xfacb, 0x4fa, 0x4fa, 0x3cde, 0x3cde, 0x23a5, 0x23a5, 0xccbf, 0xccbf, 0x30fc, 0x30fc, 0x45, 0x45, 0x1cd, 0x1cd, 0xffc8, 0xffc8, 0x401, 0x401, 0x2a7, 0x2a7, 0x11ba, 0x11ba, 0xfdd9, 0xfdd9, 0x2769, 0x2769
  .short 0xfdc7, 0xfdc7, 0xfa02, 0xfa02, 0x441, 0x441, 0x41c, 0x41c, 0xea1f, 0xea1f, 0xc505, 0xc505, 0x29df, 0x29df, 0x2873, 0x2873, 0x21f, 0x21f, 0xfa62, 0xfa62, 0x11b, 0x11b, 0xfb53, 0xfb53, 0x14e1, 0x14e1, 0xc8b5, 0xc8b5, 0xae2, 0xae2, 0xd1fa, 0xd1fa
  .short 0x640, 0x640, 0xfdc7, 0xfdc7, 0x598, 0x598, 0xff3f, 0xff3f, 0x3d85, 0x3d85, 0xea1f, 0xea1f, 0x370f, 0x370f, 0xf894, 0xf894, 0x28, 0x28, 0x1c2, 0x1c2, 0x45, 0x45, 0xffc8, 0xffc8, 0x18a, 0x18a, 0x114d, 0x114d, 0x2a7, 0x2a7, 0xfdd9, 0xfdd9
  .short 0x2ed, 0x2ed, 0x3a8, 0x3a8, 0x21f, 0x21f, 0x11b, 0x11b, 0x1ccd, 0x1ccd, 0x23fd, 0x23fd, 0x14e1, 0x14e1, 0xae2, 0xae2, 0xfcb0, 0xfcb0, 0xfd78, 0xfd78, 0x1bf, 0x1bf, 0xfd88, 0xfd88, 0xdf65, 0xdf65, 0xe716, 0xe716, 0x1130, 0x1130, 0xe7b3, 0xe7b3
  .short 0xfd8a, 0xfd8a, 0x2c8, 0x2c8, 0x4d3, 0x4d3, 0x548, 0x548, 0xe7c7, 0xe7c7, 0x1b60, 0x1b60, 0x2f7c, 0x2f7c, 0x33fc, 0x33fc, 0x598, 0x598, 0xfa37, 0xfa37, 0xfde9, 0xfde9, 0x330, 0x330, 0x370f, 0x370f, 0xc70e, 0xc70e, 0xeb6e, 0xeb6e, 0x1f60, 0x1f60
  .short 0x2af, 0x2af, 0x2aa, 0x2aa, 0xfa6e, 0xfa6e, 0xfd76, 0xfd76, 0x1a6a, 0x1a6a, 0x1a39, 0x1a39, 0xc92c, 0xc92c, 0xe702, 0xe702, 0x2ed, 0x2ed, 0x21f, 0x21f, 0x2af, 0x2af, 0xfbda, 0xfbda, 0x1ccd, 0x1ccd, 0x14e1, 0x14e1, 0x1a6a, 0x1a6a, 0xd72b, 0xd72b
  .short 0xfd8a, 0xfd8a, 0x4d3, 0x4d3, 0x582, 0x582, 0x372, 0x372, 0xe7c7, 0xe7c7, 0x2f7c, 0x2f7c, 0x3637, 0x3637, 0x21ea, 0x21ea, 0x2af, 0x2af, 0xfa6e, 0xfa6e, 0xfbda, 0xfbda, 0xfed8, 0xfed8, 0x1a6a, 0x1a6a, 0xc92c, 0xc92c, 0xd72b, 0xd72b, 0xf49e, 0xf49e
  .short 0xfce3, 0xfce3, 0xfe3c, 0xfe3c, 0xfa3c, 0xfa3c, 0x625, 0x625, 0xe15b, 0xe15b, 0xee9f, 0xee9f, 0xc73f, 0xc73f, 0x3c7b, 0x3c7b, 0x582, 0x582, 0xfa65, 0xfa65, 0x372, 0x372, 0xfeb5, 0xfeb5, 0x3637, 0x3637, 0xc8d3, 0xc8d3, 0x21ea, 0x21ea, 0xf346, 0xf346
  .short 0xff3f, 0xff3f, 0xfcd9, 0xfcd9, 0xfac5, 0xfac5, 0x4c, 0x4c, 0xf894, 0xf894, 0xe0f9, 0xe0f9, 0xcc84, 0xcc84, 0x2ec, 0x2ec, 0xfbda, 0xfbda, 0x3f2, 0x3f2, 0xfed8, 0xfed8, 0xfedf, 0xfedf, 0xd72b, 0xd72b, 0x26d6, 0x26d6, 0xf49e, 0xf49e, 0xf4e3, 0xf4e3
  .p2align 6, 0
Lkem_neon_middle:
  .byte 0x1, 0xd, 0xff, 0xc, 0xbf, 0x4e, 0xa, 0x0, 0x0, 0xd, 0x0, 0x0, 0xdc, 0xd7, 0x9, 0x0
  .p2align 6, 0
Lkem_neon_rounds:
  .quad 0x1, 0x8082, 0x800000000000808a, 0x8000000080008000, 0x808b, 0x80000001, 0x8000000080008081, 0x8000000000008009
  .quad 0x8a, 0x88, 0x80008009, 0x8000000a, 0x8000808b, 0x800000000000008b, 0x8000000000008089, 0x8000000000008003
  .quad 0x8000000000008002, 0x8000000000000080, 0x800a, 0x800000008000000a, 0x8000000080008081, 0x8000000000008080, 0x80000001, 0x8000000080008008
  .p2align 6, 0
Lkem_neon_row2_with_factors:
  .short 0x1, 0x1, 0x1, 0x1, 0x640, 0x640, 0x640, 0x640, 0xa, 0xa, 0xa, 0xa, 0x3d85, 0x3d85, 0x3d85, 0x3d85, 0x1, 0x1, 0x28, 0x28, 0x640, 0x640, 0x2ed, 0x2ed, 0xa, 0xa, 0x18a, 0x18a, 0x3d85, 0x3d85, 0x1ccd, 0x1ccd
  .short 0x1, 0x1, 0xfcb0, 0xfcb0, 0x28, 0x28, 0xfd8a, 0xfd8a, 0xa, 0xa, 0xdf65, 0xdf65, 0x18a, 0x18a, 0xe7c7, 0xe7c7, 0x640, 0x640, 0x598, 0x598, 0x2ed, 0x2ed, 0x2af, 0x2af, 0x3d85, 0x3d85, 0x370f, 0x370f, 0x1ccd, 0x1ccd, 0x1a6a, 0x1a6a
  .p2align 6, 0
Lkem_neon_row2_with:
  .byte 0x1, 0xd, 0xff, 0xc, 0xbf, 0x4e, 0xa, 0x0, 0x0, 0xd, 0x0, 0x0, 0xdc, 0xd7, 0x9, 0x0
  .p2align 6, 0
Lkem_neon_row3_with_factors:
  .short 0x1, 0x1, 0x1, 0x1, 0x640, 0x640, 0x640, 0x640, 0xa, 0xa, 0xa, 0xa, 0x3d85, 0x3d85, 0x3d85, 0x3d85, 0x1, 0x1, 0x28, 0x28, 0x640, 0x640, 0x2ed, 0x2ed, 0xa, 0xa, 0x18a, 0x18a, 0x3d85, 0x3d85, 0x1ccd, 0x1ccd
  .short 0x1, 0x1, 0xfcb0, 0xfcb0, 0x28, 0x28, 0xfd8a, 0xfd8a, 0xa, 0xa, 0xdf65, 0xdf65, 0x18a, 0x18a, 0xe7c7, 0xe7c7, 0x640, 0x640, 0x598, 0x598, 0x2ed, 0x2ed, 0x2af, 0x2af, 0x3d85, 0x3d85, 0x370f, 0x370f, 0x1ccd, 0x1ccd, 0x1a6a, 0x1a6a
  .p2align 6, 0
Lkem_neon_row3_with:
  .byte 0x1, 0xd, 0xff, 0xc, 0xbf, 0x4e, 0xa, 0x0, 0x0, 0xd, 0x0, 0x0, 0xdc, 0xd7, 0x9, 0x0
  .p2align 6, 0
Lkem_neon_row4_with_factors:
  .short 0x1, 0x1, 0x1, 0x1, 0x640, 0x640, 0x640, 0x640, 0xa, 0xa, 0xa, 0xa, 0x3d85, 0x3d85, 0x3d85, 0x3d85, 0x1, 0x1, 0x28, 0x28, 0x640, 0x640, 0x2ed, 0x2ed, 0xa, 0xa, 0x18a, 0x18a, 0x3d85, 0x3d85, 0x1ccd, 0x1ccd
  .short 0x1, 0x1, 0xfcb0, 0xfcb0, 0x28, 0x28, 0xfd8a, 0xfd8a, 0xa, 0xa, 0xdf65, 0xdf65, 0x18a, 0x18a, 0xe7c7, 0xe7c7, 0x640, 0x640, 0x598, 0x598, 0x2ed, 0x2ed, 0x2af, 0x2af, 0x3d85, 0x3d85, 0x370f, 0x370f, 0x1ccd, 0x1ccd, 0x1a6a, 0x1a6a
  .p2align 6, 0
Lkem_neon_row4_with:
  .byte 0x1, 0xd, 0xff, 0xc, 0xbf, 0x4e, 0xa, 0x0, 0x0, 0xd, 0x0, 0x0, 0xdc, 0xd7, 0x9, 0x0
  .p2align 6, 0
Lkem_neon_middle_with_factors:
  .short 0x1, 0x1, 0x62f, 0x62f, 0xfcb0, 0xfcb0, 0xfce3, 0xfce3, 0xa, 0xa, 0x3cde, 0x3cde, 0xdf65, 0xdf65, 0xe15b, 0xe15b, 0x1, 0x1, 0xfccb, 0xfccb, 0x62f, 0x62f, 0xfacb, 0xfacb, 0xa, 0xa, 0xe06f, 0xe06f, 0x3cde, 0x3cde, 0xccbf, 0xccbf
  .short 0x640, 0x640, 0x54b, 0x54b, 0xfdc7, 0xfdc7, 0x441, 0x441, 0x3d85, 0x3d85, 0x341a, 0x341a, 0xea1f, 0xea1f, 0x29df, 0x29df, 0x1, 0x1, 0xfc72, 0xfc72, 0xfccb, 0xfccb, 0x586, 0x586, 0xa, 0xa, 0xdd03, 0xdd03, 0xe06f, 0xe06f, 0x365e, 0x365e
  .short 0x28, 0x28, 0xdb, 0xdb, 0x1c2, 0x1c2, 0xffdf, 0xffdf, 0x18a, 0x18a, 0x86c, 0x86c, 0x114d, 0x114d, 0xfebb, 0xfebb, 0x640, 0x640, 0xfb35, 0xfb35, 0x54b, 0x54b, 0xfad8, 0xfad8, 0x3d85, 0x3d85, 0xd0d2, 0xd0d2, 0x341a, 0x341a, 0xcd3f, 0xcd3f
  .short 0x2ed, 0x2ed, 0x357, 0x357, 0x3a8, 0x3a8, 0x1d0, 0x1d0, 0x1ccd, 0x1ccd, 0x20e0, 0x20e0, 0x23fd, 0x23fd, 0x11d7, 0x11d7, 0x28, 0x28, 0x45, 0x45, 0xfd8a, 0xfd8a, 0x582, 0x582, 0x18a, 0x18a, 0x2a7, 0x2a7, 0xe7c7, 0xe7c7, 0x3637, 0x3637
  .short 0xfcb0, 0xfcb0, 0x1bf, 0x1bf, 0xfce3, 0xfce3, 0xfa3c, 0xfa3c, 0xdf65, 0xdf65, 0x1130, 0x1130, 0xe15b, 0xe15b, 0xc73f, 0xc73f, 0x598, 0x598, 0xfde9, 0xfde9, 0xff3f, 0xff3f, 0xfac5, 0xfac5, 0x370f, 0x370f, 0xeb6e, 0xeb6e, 0xf894, 0xf894, 0xcc84, 0xcc84
  .short 0x62f, 0x62f, 0x39f, 0x39f, 0xfacb, 0xfacb, 0x4fa, 0x4fa, 0x3cde, 0x3cde, 0x23a5, 0x23a5, 0xccbf, 0xccbf, 0x30fc, 0x30fc, 0x45, 0x45, 0x1cd, 0x1cd, 0xffc8, 0xffc8, 0x401, 0x401, 0x2a7, 0x2a7, 0x11ba, 0x11ba, 0xfdd9, 0xfdd9, 0x2769, 0x2769
  .short 0xfdc7, 0xfdc7, 0xfa02, 0xfa02, 0x441, 0x441, 0x41c, 0x41c, 0xea1f, 0xea1f, 0xc505, 0xc505, 0x29df, 0x29df, 0x2873, 0x2873, 0x21f, 0x21f, 0xfa62, 0xfa62, 0x11b, 0x11b, 0xfb53, 0xfb53, 0x14e1, 0x14e1, 0xc8b5, 0xc8b5, 0xae2, 0xae2, 0xd1fa, 0xd1fa
  .short 0x640, 0x640, 0xfdc7, 0xfdc7, 0x598, 0x598, 0xff3f, 0xff3f, 0x3d85, 0x3d85, 0xea1f, 0xea1f, 0x370f, 0x370f, 0xf894, 0xf894, 0x28, 0x28, 0x1c2, 0x1c2, 0x45, 0x45, 0xffc8, 0xffc8, 0x18a, 0x18a, 0x114d, 0x114d, 0x2a7, 0x2a7, 0xfdd9, 0xfdd9
  .short 0x2ed, 0x2ed, 0x3a8, 0x3a8, 0x21f, 0x21f, 0x11b, 0x11b, 0x1ccd, 0x1ccd, 0x23fd, 0x23fd, 0x14e1, 0x14e1, 0xae2, 0xae2, 0xfcb0, 0xfcb0, 0xfd78, 0xfd78, 0x1bf, 0x1bf, 0xfd88, 0xfd88, 0xdf65, 0xdf65, 0xe716, 0xe716, 0x1130, 0x1130, 0xe7b3, 0xe7b3
  .short 0xfd8a, 0xfd8a, 0x2c8, 0x2c8, 0x4d3, 0x4d3, 0x548, 0x548, 0xe7c7, 0xe7c7, 0x1b60, 0x1b60, 0x2f7c, 0x2f7c, 0x33fc, 0x33fc, 0x598, 0x598, 0xfa37, 0xfa37, 0xfde9, 0xfde9, 0x330, 0x330, 0x370f, 0x370f, 0xc70e, 0xc70e, 0xeb6e, 0xeb6e, 0x1f60, 0x1f60
  .short 0x2af, 0x2af, 0x2aa, 0x2aa, 0xfa6e, 0xfa6e, 0xfd76, 0xfd76, 0x1a6a, 0x1a6a, 0x1a39, 0x1a39, 0xc92c, 0xc92c, 0xe702, 0xe702, 0x2ed, 0x2ed, 0x21f, 0x21f, 0x2af, 0x2af, 0xfbda, 0xfbda, 0x1ccd, 0x1ccd, 0x14e1, 0x14e1, 0x1a6a, 0x1a6a, 0xd72b, 0xd72b
  .short 0xfd8a, 0xfd8a, 0x4d3, 0x4d3, 0x582, 0x582, 0x372, 0x372, 0xe7c7, 0xe7c7, 0x2f7c, 0x2f7c, 0x3637, 0x3637, 0x21ea, 0x21ea, 0x2af, 0x2af, 0xfa6e, 0xfa6e, 0xfbda, 0xfbda, 0xfed8, 0xfed8, 0x1a6a, 0x1a6a, 0xc92c, 0xc92c, 0xd72b, 0xd72b, 0xf49e, 0xf49e
  .short 0xfce3, 0xfce3, 0xfe3c, 0xfe3c, 0xfa3c, 0xfa3c, 0x625, 0x625, 0xe15b, 0xe15b, 0xee9f, 0xee9f, 0xc73f, 0xc73f, 0x3c7b, 0x3c7b, 0x582, 0x582, 0xfa65, 0xfa65, 0x372, 0x372, 0xfeb5, 0xfeb5, 0x3637, 0x3637, 0xc8d3, 0xc8d3, 0x21ea, 0x21ea, 0xf346, 0xf346
  .short 0xff3f, 0xff3f, 0xfcd9, 0xfcd9, 0xfac5, 0xfac5, 0x4c, 0x4c, 0xf894, 0xf894, 0xe0f9, 0xe0f9, 0xcc84, 0xcc84, 0x2ec, 0x2ec, 0xfbda, 0xfbda, 0x3f2, 0x3f2, 0xfed8, 0xfed8, 0xfedf, 0xfedf, 0xd72b, 0xd72b, 0x26d6, 0x26d6, 0xf49e, 0xf49e, 0xf4e3, 0xf4e3
  .p2align 6, 0
Lkem_neon_middle_with:
  .byte 0x1, 0xd, 0xff, 0xc, 0xbf, 0x4e, 0xa, 0x0, 0x0, 0xd, 0x0, 0x0, 0xdc, 0xd7, 0x9, 0x0
  .p2align 6, 0
Lkem_neon_finish_u10_factors:
  .short 0x663, 0x663, 0x124, 0x124, 0xd5, 0xd5, 0x258, 0x258, 0x3ede, 0x3ede, 0xb3a, 0xb3a, 0x831, 0x831, 0x1712, 0x1712, 0xfd14, 0xfd14, 0xffd4, 0xffd4, 0x61c, 0x61c, 0x5c, 0x5c, 0xe33d, 0xe33d, 0xfe4f, 0xfe4f, 0x3c23, 0x3c23, 0x38a, 0x38a
  .short 0x624, 0x624, 0xfe11, 0xfe11, 0x3b6, 0x3b6, 0x40b, 0x40b, 0x3c72, 0x3c72, 0xecf8, 0xecf8, 0x2487, 0x2487, 0x27cc, 0x27cc, 0x410, 0x410, 0x101, 0x101, 0xfc3c, 0xfc3c, 0xfcb8, 0xfcb8, 0x27fd, 0x27fd, 0x9e2, 0x9e2, 0xdaef, 0xdaef, 0xdfb4, 0xdfb4
  .short 0xf9b0, 0xf9b0, 0xfb0a, 0xfb0a, 0xfca6, 0xfca6, 0x219, 0x219, 0xc1dd, 0xc1dd, 0xcf2b, 0xcf2b, 0xdf03, 0xdf03, 0x14a6, 0x14a6, 0xfa01, 0xfa01, 0x2b5, 0x2b5, 0xface, 0xface, 0xfa57, 0xfa57, 0xc4fb, 0xc4fb, 0x1aa5, 0x1aa5, 0xccdd, 0xccdd, 0xc849, 0xc849
  .short 0xfa50, 0xfa50, 0x132, 0x132, 0x12, 0x12, 0x498, 0x498, 0xc804, 0xc804, 0xbc4, 0xbc4, 0xb1, 0xb1, 0x2d38, 0x2d38, 0x109, 0x109, 0xf9f1, 0xf9f1, 0xfa4a, 0xfa4a, 0xffaa, 0xffaa, 0xa30, 0xa30, 0xc45d, 0xc45d, 0xc7c9, 0xc7c9, 0xfcb1, 0xfcb1
  .short 0xfb64, 0xfb64, 0xf99c, 0xf99c, 0xfa45, 0xfa45, 0x2b9, 0x2b9, 0xd2a1, 0xd2a1, 0xc119, 0xc119, 0xc798, 0xc798, 0x1acd, 0x1acd, 0x29, 0x29, 0x621, 0x621, 0xfd4d, 0xfd4d, 0x15f, 0x15f, 0x194, 0x194, 0x3c54, 0x3c54, 0xe56e, 0xe56e, 0xd7f, 0xd7f
  .short 0xfe8d, 0xfe8d, 0xae, 0xae, 0x565, 0x565, 0x5ac, 0x5ac, 0xf1bc, 0xf1bc, 0x6b1, 0x6b1, 0x3519, 0x3519, 0x37d4, 0x37d4, 0x674, 0x674, 0x125, 0x125, 0x56c, 0x56c, 0xfeca, 0xfeca, 0x3f85, 0x3f85, 0xb44, 0xb44, 0x355e, 0x355e, 0xf415, 0xf415
  .short 0xfa93, 0xfa93, 0xfc9f, 0xfc9f, 0xfbfa, 0xfbfa, 0x5e2, 0x5e2, 0xca98, 0xca98, 0xdebe, 0xdebe, 0xd866, 0xd866, 0x39e8, 0x39e8, 0xfa3a, 0xfa3a, 0x440, 0x440, 0x40, 0x40, 0xfaa9, 0xfaa9, 0xc72c, 0xc72c, 0x29d5, 0x29d5, 0x276, 0x276, 0xcb70, 0xcb70
  .short 0xf991, 0xf991, 0xfbcc, 0xfbcc, 0x2d0, 0x2d0, 0x1b2, 0x1b2, 0xc0ac, 0xc0ac, 0xd6a1, 0xd6a1, 0x1baf, 0x1baf, 0x10b0, 0x10b0, 0x265, 0x265, 0x4bb, 0x4bb, 0x5a2, 0x5a2, 0xff91, 0xff91, 0x1792, 0x1792, 0x2e90, 0x2e90, 0x3772, 0x3772, 0xfbbb, 0xfbbb
  .short 0xfdae, 0xfdae, 0x474, 0x474, 0x4da, 0x4da, 0x4e0, 0x4e0, 0xe929, 0xe929, 0x2bd5, 0x2bd5, 0x2fc1, 0x2fc1, 0x2ffc, 0x2ffc, 0x668, 0x668, 0xfe15, 0xfe15, 0xfc10, 0xfc10, 0x2d4, 0x2d4, 0x3f0f, 0x3f0f, 0xed1f, 0xed1f, 0xd93e, 0xd93e, 0x1bd6, 0x1bd6
  .short 0xfa0c, 0xfa0c, 0x12e, 0x12e, 0xfab7, 0xfab7, 0x5cf, 0x5cf, 0xc567, 0xc567, 0xb9d, 0xb9d, 0xcbfa, 0xcbfa, 0x392d, 0x392d, 0xfe0c, 0xfe0c, 0xf9c4, 0xf9c4, 0xfbcf, 0xfbcf, 0x394, 0x394, 0xecc6, 0xecc6, 0xc2a2, 0xc2a2, 0xd6be, 0xd6be, 0x2338, 0x2338
  .short 0x409, 0x409, 0xfae2, 0xfae2, 0xfb1c, 0xfb1c, 0x13e, 0x13e, 0x27b8, 0x27b8, 0xcda1, 0xcda1, 0xcfdc, 0xcfdc, 0xc3a, 0xc3a, 0x322, 0x322, 0xf3, 0xf3, 0xfcff, 0xfcff, 0xfa78, 0xfa78, 0x1ed6, 0x1ed6, 0x958, 0x958, 0xe26f, 0xe26f, 0xc98e, 0xc98e
  .short 0x2bc, 0x2bc, 0xed, 0xed, 0xfb77, 0xfb77, 0x2cb, 0x2cb, 0x1aea, 0x1aea, 0x91d, 0x91d, 0xd35c, 0xd35c, 0x1b7e, 0x1b7e, 0x4c1, 0x4c1, 0xfa29, 0xfa29, 0x43f, 0x43f, 0xfba9, 0xfba9, 0x2ecb, 0x2ecb, 0xc684, 0xc684, 0x29cc, 0x29cc, 0xd548, 0xd548
  .short 0xfe37, 0xfe37, 0xfc12, 0xfc12, 0xff01, 0xff01, 0xfff1, 0xfff1, 0xee6e, 0xee6e, 0xd952, 0xd952, 0xf632, 0xf632, 0xff6c, 0xff6c, 0xfc2c, 0xfc2c, 0x14e, 0x14e, 0xfe8c, 0xfe8c, 0xfc17, 0xfc17, 0xda52, 0xda52, 0xcd8, 0xcd8, 0xf1b2, 0xf1b2, 0xd983, 0xd983
  .short 0xfbf2, 0xfbf2, 0xfb2c, 0xfb2c, 0xfca8, 0xfca8, 0xfe46, 0xfe46, 0xd817, 0xd817, 0xd07a, 0xd07a, 0xdf16, 0xdf16, 0xef01, 0xef01, 0xffe6, 0xffe6, 0xfdb3, 0xfdb3, 0x165, 0x165, 0x15, 0x15, 0xff00, 0xff00, 0xe95a, 0xe95a, 0xdba, 0xdba, 0xcf, 0xcf
  .short 0x55c, 0x55c, 0x360, 0x360, 0xff6f, 0xff6f, 0xfdac, 0xfdac, 0x34c1, 0x34c1, 0x2139, 0x2139, 0xfa6d, 0xfa6d, 0xe915, 0xe915, 0xfb46, 0xfb46, 0xfef5, 0xfef5, 0xfce1, 0xfce1, 0xffd1, 0xffd1, 0xd17a, 0xd17a, 0xf5bc, 0xf5bc, 0xe147, 0xe147, 0xfe31, 0xfe31
  .short 0x558, 0x558, 0xfe05, 0xfe05, 0xa6, 0xa6, 0xfaaf, 0xfaaf, 0x3499, 0x3499, 0xec81, 0xec81, 0x662, 0x662, 0xcbab, 0xcbab, 0xfb19, 0xfb19, 0x7a, 0x7a, 0xcb, 0xcb, 0xfb75, 0xfb75, 0xcfbf, 0xcfbf, 0x4b1, 0x4b1, 0x7ce, 0x7ce, 0xd348, 0xd348
  .p2align 6, 0
Lkem_neon_finish_u10:
  .byte 0x2d, 0x31, 0x31, 0x35, 0x29, 0x2d, 0x2d, 0x31, 0x29, 0x2d, 0x2d, 0x31, 0x25, 0x29, 0x29, 0x2d, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0x83, 0x83, 0x83, 0x83, 0x83, 0x83, 0x83, 0x83, 0x83, 0x83, 0x83, 0x83, 0x83, 0x83, 0x83, 0x83, 0x1, 0xd, 0xff, 0xc, 0xbf, 0x4e, 0xa, 0x0, 0x0, 0xd, 0x0, 0x0, 0xdc, 0xd7, 0x9, 0x0
  .byte 0x80, 0x6, 0x80, 0x6, 0x80, 0x6, 0x80, 0x6, 0x80, 0x6, 0x80, 0x6, 0x80, 0x6, 0x80, 0x6, 0x6, 0x0, 0x0, 0x0, 0x6, 0x0, 0x0, 0x0, 0x6, 0x0, 0x0, 0x0, 0x6, 0x0, 0x0, 0x0, 0x6, 0x0, 0x0, 0x0, 0xfa, 0xff, 0xff, 0xff, 0x6, 0x0, 0x0, 0x0, 0xfa, 0xff, 0xff, 0xff, 0x0, 0x1, 0x2, 0x3, 0x4, 0x8, 0x9, 0xa, 0xb, 0xc, 0x10, 0x11, 0x12, 0x13, 0x14, 0x18
  .byte 0x4, 0x8, 0x9, 0xa, 0xb, 0xc, 0x10, 0x11, 0x12, 0x13, 0x14, 0x18, 0x19, 0x1a, 0x1b, 0x1c
  .p2align 6, 0
Lkem_neon_finish_u11_factors:
  .short 0xffc5, 0xffc5, 0x248, 0x248, 0x1aa, 0x1aa, 0x4b0, 0x4b0, 0xfdbb, 0xfdbb, 0x1674, 0x1674, 0x1061, 0x1061, 0x2e24, 0x2e24, 0xfa28, 0xfa28, 0xffa8, 0xffa8, 0xff37, 0xff37, 0xb8, 0xb8, 0xc67b, 0xc67b, 0xfc9e, 0xfc9e, 0xf846, 0xf846, 0x713, 0x713
  .short 0xff47, 0xff47, 0xfc22, 0xfc22, 0xfa6b, 0xfa6b, 0xfb15, 0xfb15, 0xf8e3, 0xf8e3, 0xd9ef, 0xd9ef, 0xc90e, 0xc90e, 0xcf97, 0xcf97, 0xfb1f, 0xfb1f, 0x202, 0x202, 0x579, 0x579, 0x671, 0x671, 0xcffa, 0xcffa, 0x13c3, 0x13c3, 0x35de, 0x35de, 0x3f67, 0x3f67
  .short 0x61, 0x61, 0x315, 0x315, 0x64d, 0x64d, 0x432, 0x432, 0x3bb, 0x3bb, 0x1e56, 0x1e56, 0x3e05, 0x3e05, 0x294c, 0x294c, 0x103, 0x103, 0x56a, 0x56a, 0x29d, 0x29d, 0x1af, 0x1af, 0x9f5, 0x9f5, 0x354b, 0x354b, 0x19b9, 0x19b9, 0x1092, 0x1092
  .short 0x1a1, 0x1a1, 0x264, 0x264, 0x24, 0x24, 0xfc2f, 0xfc2f, 0x1009, 0x1009, 0x1788, 0x1788, 0x162, 0x162, 0xda6f, 0xda6f, 0x212, 0x212, 0xe3, 0xe3, 0x195, 0x195, 0xff54, 0xff54, 0x1461, 0x1461, 0x8ba, 0x8ba, 0xf92, 0xf92, 0xf963, 0xf963
  .short 0x3c9, 0x3c9, 0x39, 0x39, 0x18b, 0x18b, 0x572, 0x572, 0x2542, 0x2542, 0x231, 0x231, 0xf30, 0xf30, 0x3599, 0x3599, 0x52, 0x52, 0xff41, 0xff41, 0xfa9a, 0xfa9a, 0x2be, 0x2be, 0x327, 0x327, 0xf8a8, 0xf8a8, 0xcadd, 0xcadd, 0x1afe, 0x1afe
  .short 0xfd1a, 0xfd1a, 0x15c, 0x15c, 0xfdc9, 0xfdc9, 0xfe57, 0xfe57, 0xe378, 0xe378, 0xd61, 0xd61, 0xea33, 0xea33, 0xefa9, 0xefa9, 0xffe7, 0xffe7, 0x24a, 0x24a, 0xfdd7, 0xfdd7, 0xfd94, 0xfd94, 0xff0a, 0xff0a, 0x1688, 0x1688, 0xeabd, 0xeabd, 0xe829, 0xe829
  .short 0x227, 0x227, 0x63f, 0x63f, 0x4f5, 0x4f5, 0xfec3, 0xfec3, 0x1530, 0x1530, 0x3d7b, 0x3d7b, 0x30cb, 0x30cb, 0xf3d0, 0xf3d0, 0x175, 0x175, 0xfb7f, 0xfb7f, 0x80, 0x80, 0x253, 0x253, 0xe58, 0xe58, 0xd3ab, 0xd3ab, 0x4ec, 0x4ec, 0x16e1, 0x16e1
  .short 0x23, 0x23, 0x499, 0x499, 0x5a0, 0x5a0, 0x364, 0x364, 0x159, 0x159, 0x2d41, 0x2d41, 0x375e, 0x375e, 0x2160, 0x2160, 0x4ca, 0x4ca, 0xfc75, 0xfc75, 0xfe43, 0xfe43, 0xff22, 0xff22, 0x2f24, 0x2f24, 0xdd20, 0xdd20, 0xeee4, 0xeee4, 0xf777, 0xf777
  .short 0xfb5c, 0xfb5c, 0xfbe7, 0xfbe7, 0xfcb3, 0xfcb3, 0xfcbf, 0xfcbf, 0xd252, 0xd252, 0xd7aa, 0xd7aa, 0xdf82, 0xdf82, 0xdff9, 0xdff9, 0xffcf, 0xffcf, 0xfc2a, 0xfc2a, 0x521, 0x521, 0x5a8, 0x5a8, 0xfe1e, 0xfe1e, 0xda3e, 0xda3e, 0x327c, 0x327c, 0x37ad, 0x37ad
  .short 0x119, 0x119, 0x25c, 0x25c, 0x26f, 0x26f, 0xfe9d, 0xfe9d, 0xace, 0xace, 0x1739, 0x1739, 0x17f4, 0x17f4, 0xf25a, 0xf25a, 0xfc18, 0xfc18, 0x89, 0x89, 0x49f, 0x49f, 0xfa27, 0xfa27, 0xd98d, 0xd98d, 0x545, 0x545, 0x2d7d, 0x2d7d, 0xc671, 0xc671
  .short 0xfb11, 0xfb11, 0x2c5, 0x2c5, 0x339, 0x339, 0x27c, 0x27c, 0xcf70, 0xcf70, 0x1b43, 0x1b43, 0x1fb9, 0x1fb9, 0x1874, 0x1874, 0x644, 0x644, 0x1e6, 0x1e6, 0xf9fe, 0xf9fe, 0x1f1, 0x1f1, 0x3dac, 0x3dac, 0x12b0, 0x12b0, 0xc4dd, 0xc4dd, 0x131c, 0x131c
  .short 0x578, 0x578, 0x1da, 0x1da, 0x3ef, 0x3ef, 0x596, 0x596, 0x35d4, 0x35d4, 0x123a, 0x123a, 0x26b8, 0x26b8, 0x36fc, 0x36fc, 0xfc81, 0xfc81, 0x153, 0x153, 0xfb7d, 0xfb7d, 0x453, 0x453, 0xdd96, 0xdd96, 0xd09, 0xd09, 0xd397, 0xd397, 0x2a90, 0x2a90
  .short 0xfc6e, 0xfc6e, 0x525, 0x525, 0xfe02, 0xfe02, 0xffe2, 0xffe2, 0xdcdb, 0xdcdb, 0x32a3, 0x32a3, 0xec64, 0xec64, 0xfed9, 0xfed9, 0x559, 0x559, 0x29c, 0x29c, 0xfd18, 0xfd18, 0x52f, 0x52f, 0x34a3, 0x34a3, 0x19af, 0x19af, 0xe365, 0xe365, 0x3306, 0x3306
  .short 0x4e5, 0x4e5, 0x359, 0x359, 0x651, 0x651, 0xfc8c, 0xfc8c, 0x302e, 0x302e, 0x20f4, 0x20f4, 0x3e2c, 0x3e2c, 0xde03, 0xde03, 0xffcc, 0xffcc, 0xfb66, 0xfb66, 0x2ca, 0x2ca, 0x2a, 0x2a, 0xfe00, 0xfe00, 0xd2b5, 0xd2b5, 0x1b74, 0x1b74, 0x19d, 0x19d
  .short 0xfdb7, 0xfdb7, 0xf9bf, 0xf9bf, 0xfede, 0xfede, 0xfb58, 0xfb58, 0xe982, 0xe982, 0xc271, 0xc271, 0xf4d9, 0xf4d9, 0xd22b, 0xd22b, 0x38d, 0x38d, 0xfdea, 0xfdea, 0xf9c2, 0xf9c2, 0xffa2, 0xffa2, 0x22f3, 0x22f3, 0xeb78, 0xeb78, 0xc28f, 0xc28f, 0xfc63, 0xfc63
  .short 0xfdaf, 0xfdaf, 0xfc0a, 0xfc0a, 0x14c, 0x14c, 0x25f, 0x25f, 0xe933, 0xe933, 0xd903, 0xd903, 0xcc4, 0xcc4, 0x1757, 0x1757, 0x333, 0x333, 0xf4, 0xf4, 0x196, 0x196, 0x3eb, 0x3eb, 0x1f7e, 0x1f7e, 0x962, 0x962, 0xf9c, 0xf9c, 0x2691, 0x2691
  .p2align 6, 0
Lkem_neon_finish_u11:
  .byte 0x2d, 0x35, 0x35, 0x3d, 0x25, 0x2d, 0x2d, 0x35, 0x25, 0x2d, 0x2d, 0x35, 0x1d, 0x25, 0x25, 0x2d, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0x83, 0x83, 0x83, 0x83, 0x83, 0x83, 0x83, 0x83, 0x83, 0x83, 0x83, 0x83, 0x83, 0x83, 0x83, 0x83, 0x1, 0xd, 0xff, 0xc, 0xbf, 0x4e, 0xa, 0x0, 0x0, 0xd, 0x0, 0x0, 0xdc, 0xd7, 0x9, 0x0
  .byte 0x80, 0x6, 0x80, 0x6, 0x80, 0x6, 0x80, 0x6, 0x80, 0x6, 0x80, 0x6, 0x80, 0x6, 0x80, 0x6, 0x5, 0x0, 0x0, 0x0, 0x5, 0x0, 0x0, 0x0, 0x5, 0x0, 0x0, 0x0, 0x5, 0x0, 0x0, 0x0, 0x5, 0x0, 0x0, 0x0, 0xfb, 0xff, 0xff, 0xff, 0x5, 0x0, 0x0, 0x0, 0xfb, 0xff, 0xff, 0xff, 0x0, 0x1, 0x2, 0x3, 0x4, 0x5, 0x6, 0x7, 0x10, 0x11, 0x12, 0x8, 0x9, 0xa, 0xb, 0xc
  .byte 0x6, 0x7, 0x10, 0x11, 0x12, 0x8, 0x9, 0xa, 0xb, 0xc, 0xd, 0xe, 0xf, 0x18, 0x19, 0x1a
  .p2align 6, 0
Lkem_neon_finish_v4_factors:
  .short 0x5fe, 0x5fe, 0x5b5, 0x5b5, 0xfbbf, 0xfbbf, 0xfb29, 0xfb29, 0x3afb, 0x3afb, 0x382d, 0x382d, 0xd621, 0xd621, 0xd05c, 0xd05c, 0xfbe4, 0xfbe4, 0xfbef, 0xfbef, 0xfa68, 0xfa68, 0xfa51, 0xfa51, 0xd78d, 0xd78d, 0xd7f9, 0xd7f9, 0xc8f1, 0xc8f1, 0xc80e, 0xc80e
  .short 0x5c9, 0x5c9, 0xfc84, 0xfc84, 0x217, 0x217, 0xfdd4, 0xfdd4, 0x38f2, 0x38f2, 0xddb4, 0xddb4, 0x1492, 0x1492, 0xea9f, 0xea9f, 0xfcd0, 0xfcd0, 0xffd0, 0xffd0, 0xc1, 0xc1, 0x193, 0x193, 0xe0a0, 0xe0a0, 0xfe28, 0xfe28, 0x76c, 0x76c, 0xf7f, 0xf7f
  .short 0x327, 0x327, 0xfde4, 0xfde4, 0x53b, 0x53b, 0xfaf4, 0xfaf4, 0x1f07, 0x1f07, 0xeb3d, 0xeb3d, 0x337c, 0x337c, 0xce53, 0xce53, 0xffb4, 0xffb4, 0x247, 0x247, 0xfd13, 0xfd13, 0xfb3d, 0xfb3d, 0xfd14, 0xfd14, 0x166b, 0x166b, 0xe333, 0xe333, 0xd121, 0xd121
  .short 0xfca9, 0xfca9, 0x2dd, 0x2dd, 0xfc58, 0xfc58, 0xfb32, 0xfb32, 0xdf20, 0xdf20, 0x1c2f, 0x1c2f, 0xdc03, 0xdc03, 0xd0b5, 0xd0b5, 0xfe30, 0xfe30, 0x2f4, 0x2f4, 0xfde1, 0xfde1, 0x477, 0x477, 0xee29, 0xee29, 0x1d11, 0x1d11, 0xeb1f, 0xeb1f, 0x2bf3, 0x2bf3
  .short 0x59e, 0x59e, 0xfa36, 0xfa36, 0xfee5, 0xfee5, 0x177, 0x177, 0x374b, 0x374b, 0xc704, 0xc704, 0xf51e, 0xf51e, 0xe6b, 0xe6b, 0x4ad, 0x4ad, 0x665, 0x665, 0xfd51, 0xfd51, 0xf9b9, 0xf9b9, 0x2e06, 0x2e06, 0x3ef1, 0x3ef1, 0xe596, 0xe596, 0xc236, 0xc236
  .short 0xfd56, 0xfd56, 0x3ab, 0x3ab, 0x592, 0x592, 0x427, 0x427, 0xe5c7, 0xe5c7, 0x241b, 0x241b, 0x36d4, 0x36d4, 0x28df, 0x28df, 0x28a, 0x28a, 0x581, 0x581, 0x426, 0x426, 0xfdf3, 0xfdf3, 0x18fe, 0x18fe, 0x362d, 0x362d, 0x28d5, 0x28d5, 0xebd0, 0xebd0
  .short 0xfc0e, 0xfc0e, 0xf9a6, 0xf9a6, 0x128, 0x128, 0x630, 0x630, 0xd92a, 0xd92a, 0xc17b, 0xc17b, 0xb62, 0xb62, 0x3ce8, 0x3ce8, 0x121, 0x121, 0x11, 0x11, 0x1, 0x1, 0x497, 0x497, 0xb1d, 0xb1d, 0xa7, 0xa7, 0xa, 0xa, 0x2d2e, 0x2d2e
  .short 0xfc72, 0xfc72, 0xfd7f, 0xfd7f, 0xfccb, 0xfccb, 0x2df, 0x2df, 0xdd03, 0xdd03, 0xe75b, 0xe75b, 0xe06f, 0xe06f, 0x1c43, 0x1c43, 0x586, 0x586, 0x117, 0x117, 0x62f, 0x62f, 0xfc8a, 0xfc8a, 0x365e, 0x365e, 0xaba, 0xaba, 0x3cde, 0x3cde, 0xddef, 0xddef
  .short 0x39f, 0x39f, 0x282, 0x282, 0xfacb, 0xfacb, 0xf993, 0xf993, 0x23a5, 0x23a5, 0x18af, 0x18af, 0xccbf, 0xccbf, 0xc0c0, 0xc0c0, 0x4fa, 0x4fa, 0xfbb4, 0xfbb4, 0xfcb0, 0xfcb0, 0xfbfb, 0xfbfb, 0x30fc, 0x30fc, 0xd5b4, 0xd5b4, 0xdf65, 0xdf65, 0xd86f, 0xd86f
  .short 0xfd78, 0xfd78, 0x3ad, 0x3ad, 0x1bf, 0x1bf, 0xfd0b, 0xfd0b, 0xe716, 0xe716, 0x242e, 0x242e, 0x1130, 0x1130, 0xe2e5, 0xe2e5, 0xfd88, 0xfd88, 0xff17, 0xff17, 0xfce3, 0xfce3, 0xfbfe, 0xfbfe, 0xe7b3, 0xe7b3, 0xf70b, 0xf70b, 0xe15b, 0xe15b, 0xd88d, 0xd88d
  .short 0xfe3c, 0xfe3c, 0x604, 0x604, 0xfa3c, 0xfa3c, 0x6d, 0x6d, 0xee9f, 0xee9f, 0x3b37, 0x3b37, 0xc73f, 0xc73f, 0x431, 0x431, 0x625, 0x625, 0x2a8, 0x2a8, 0x28, 0x28, 0x18a, 0x18a, 0x3c7b, 0x3c7b, 0x1a25, 0x1a25, 0x18a, 0x18a, 0xf26, 0xf26
  .short 0xdb, 0xdb, 0x3e0, 0x3e0, 0x1c2, 0x1c2, 0xfdcf, 0xfdcf, 0x86c, 0x86c, 0x2624, 0x2624, 0x114d, 0x114d, 0xea6e, 0xea6e, 0xffdf, 0xffdf, 0x495, 0x495, 0x45, 0x45, 0x49b, 0x49b, 0xfebb, 0xfebb, 0x2d1a, 0x2d1a, 0x2a7, 0x2a7, 0x2d55, 0x2d55
  .short 0x1cd, 0x1cd, 0xfc48, 0xfc48, 0xffc8, 0xffc8, 0x30c, 0x30c, 0x11ba, 0x11ba, 0xdb65, 0xdb65, 0xfdd9, 0xfdd9, 0x1dfe, 0x1dfe, 0x401, 0x401, 0xfd2d, 0xfd2d, 0xfd8a, 0xfd8a, 0xfb44, 0xfb44, 0x2769, 0x2769, 0xe433, 0xe433, 0xe7c7, 0xe7c7, 0xd166, 0xd166
  .short 0x2c8, 0x2c8, 0x3fd, 0x3fd, 0x4d3, 0x4d3, 0xfec1, 0xfec1, 0x1b60, 0x1b60, 0x2742, 0x2742, 0x2f7c, 0x2f7c, 0xf3bc, 0xf3bc, 0x548, 0x548, 0x29b, 0x29b, 0x582, 0x582, 0xfbbc, 0xfbbc, 0x33fc, 0x33fc, 0x19a5, 0x19a5, 0x3637, 0x3637, 0xd603, 0xd603
  .short 0xfa65, 0xfa65, 0xf98d, 0xf98d, 0x372, 0x372, 0x407, 0x407, 0xc8d3, 0xc8d3, 0xc085, 0xc085, 0x21ea, 0x21ea, 0x27a4, 0x27a4, 0xfeb5, 0xfeb5, 0x238, 0x238, 0x640, 0x640, 0xfc8b, 0xfc8b, 0xf346, 0xf346, 0x15d7, 0x15d7, 0x3d85, 0x3d85, 0xddf9, 0xddf9
  .short 0xfb35, 0xfb35, 0xfef4, 0xfef4, 0x54b, 0x54b, 0x35f, 0x35f, 0xd0d2, 0xd0d2, 0xf5b2, 0xf5b2, 0x341a, 0x341a, 0x212f, 0x212f, 0xfad8, 0xfad8, 0x13a, 0x13a, 0xfdc7, 0xfdc7, 0x22a, 0x22a, 0xcd3f, 0xcd3f, 0xc13, 0xc13, 0xea1f, 0xea1f, 0x154d, 0x154d
  .p2align 6, 0
Lkem_neon_finish_v4:
  .byte 0x0, 0x10, 0x10, 0x20, 0xf0, 0x0, 0x0, 0x10, 0xf0, 0x0, 0x0, 0x10, 0xe0, 0xf0, 0xf0, 0x0, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x2, 0x4, 0x8, 0x10, 0x20, 0x40, 0x80, 0x1, 0x2, 0x4, 0x8, 0x10, 0x20, 0x40, 0x80
  .byte 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x83, 0x2d, 0x83, 0x2d, 0x83, 0x2d, 0x83, 0x2d, 0x83, 0x2d, 0x83, 0x2d, 0x83, 0x2d, 0x83, 0x2d, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x3, 0x3, 0x3, 0x3, 0x3, 0x3, 0x3, 0x3, 0x1, 0xd, 0xff, 0xc, 0xbf, 0x4e, 0xa, 0x0, 0x0, 0xd, 0x0, 0x0, 0xdc, 0xd7, 0x9, 0x0
  .p2align 6, 0
Lkem_neon_finish_v5_factors:
  .short 0xfefb, 0xfefb, 0xfe69, 0xfe69, 0x47f, 0x47f, 0x353, 0x353, 0xf5f7, 0xf5f7, 0xf05a, 0xf05a, 0x2c42, 0x2c42, 0x20b9, 0x20b9, 0x4c9, 0x4c9, 0x4df, 0x4df, 0x1d1, 0x1d1, 0x1a3, 0x1a3, 0x2f1a, 0x2f1a, 0x2ff2, 0x2ff2, 0x11e1, 0x11e1, 0x101c, 0x101c
  .short 0xfe91, 0xfe91, 0x609, 0x609, 0x42e, 0x42e, 0xfba8, 0xfba8, 0xf1e4, 0xf1e4, 0x3b68, 0x3b68, 0x2924, 0x2924, 0xd53e, 0xd53e, 0xf9a0, 0xf9a0, 0xffa0, 0xffa0, 0x182, 0x182, 0x326, 0x326, 0xc140, 0xc140, 0xfc4f, 0xfc4f, 0xed7, 0xed7, 0x1efe, 0x1efe
  .short 0x64e, 0x64e, 0xfbc8, 0xfbc8, 0xfd75, 0xfd75, 0x2e9, 0x2e9, 0x3e0f, 0x3e0f, 0xd679, 0xd679, 0xe6f8, 0xe6f8, 0x1ca5, 0x1ca5, 0xff68, 0xff68, 0x48e, 0x48e, 0xfa26, 0xfa26, 0x37b, 0x37b, 0xfa28, 0xfa28, 0x2cd5, 0x2cd5, 0xc667, 0xc667, 0x2242, 0x2242
  .short 0x653, 0x653, 0x5ba, 0x5ba, 0x5b1, 0x5b1, 0x365, 0x365, 0x3e40, 0x3e40, 0x385e, 0x385e, 0x3806, 0x3806, 0x216a, 0x216a, 0xfc60, 0xfc60, 0x5e8, 0x5e8, 0xfbc2, 0xfbc2, 0xfbed, 0xfbed, 0xdc52, 0xdc52, 0x3a23, 0x3a23, 0xd63e, 0xd63e, 0xd7e6, 0xd7e6
  .short 0xfe3b, 0xfe3b, 0x16d, 0x16d, 0xfdca, 0xfdca, 0x2ee, 0x2ee, 0xee95, 0xee95, 0xe09, 0xe09, 0xea3d, 0xea3d, 0x1cd6, 0x1cd6, 0xfc59, 0xfc59, 0xffc9, 0xffc9, 0xfaa2, 0xfaa2, 0x73, 0x73, 0xdc0d, 0xdc0d, 0xfde3, 0xfde3, 0xcb2b, 0xcb2b, 0x46c, 0x46c
  .short 0xfaac, 0xfaac, 0xfa55, 0xfa55, 0xfe23, 0xfe23, 0xfb4d, 0xfb4d, 0xcb8e, 0xcb8e, 0xc836, 0xc836, 0xeda9, 0xeda9, 0xd1bf, 0xd1bf, 0x514, 0x514, 0xfe01, 0xfe01, 0xfb4b, 0xfb4b, 0xfbe6, 0xfbe6, 0x31fc, 0x31fc, 0xec5a, 0xec5a, 0xd1ab, 0xd1ab, 0xd7a1, 0xd7a1
  .short 0x51d, 0x51d, 0x4d, 0x4d, 0x250, 0x250, 0xff5f, 0xff5f, 0x3255, 0x3255, 0x2f6, 0x2f6, 0x16c3, 0x16c3, 0xf9cf, 0xf9cf, 0x242, 0x242, 0x22, 0x22, 0x2, 0x2, 0xfc2d, 0xfc2d, 0x1639, 0x1639, 0x14f, 0x14f, 0x14, 0x14, 0xda5c, 0xda5c
  .short 0x5e5, 0x5e5, 0xfafe, 0xfafe, 0xf996, 0xf996, 0x5be, 0x5be, 0x3a05, 0x3a05, 0xceb5, 0xceb5, 0xc0dd, 0xc0dd, 0x3885, 0x3885, 0xfe0b, 0xfe0b, 0x22e, 0x22e, 0xff5d, 0xff5d, 0x615, 0x615, 0xecbd, 0xecbd, 0x1575, 0x1575, 0xf9bc, 0xf9bc, 0x3bde, 0x3bde
  .short 0xfa3d, 0xfa3d, 0x504, 0x504, 0x297, 0x297, 0x27, 0x27, 0xc749, 0xc749, 0x315f, 0x315f, 0x197e, 0x197e, 0x180, 0x180, 0xfcf3, 0xfcf3, 0x469, 0x469, 0x661, 0x661, 0x4f7, 0x4f7, 0xe1f8, 0xe1f8, 0x2b69, 0x2b69, 0x3eca, 0x3eca, 0x30df, 0x30df
  .short 0xfaf0, 0xfaf0, 0xfa59, 0xfa59, 0x37e, 0x37e, 0xfa16, 0xfa16, 0xce2b, 0xce2b, 0xc85d, 0xc85d, 0x2260, 0x2260, 0xc5c9, 0xc5c9, 0xfb10, 0xfb10, 0xfe2e, 0xfe2e, 0xf9c6, 0xf9c6, 0x4fd, 0x4fd, 0xcf66, 0xcf66, 0xee15, 0xee15, 0xc2b6, 0xc2b6, 0x311a, 0x311a
  .short 0xfc78, 0xfc78, 0xff07, 0xff07, 0x179, 0x179, 0xda, 0xda, 0xdd3e, 0xdd3e, 0xf66d, 0xf66d, 0xe7f, 0xe7f, 0x862, 0x862, 0xff49, 0xff49, 0x550, 0x550, 0x50, 0x50, 0x314, 0x314, 0xf8f7, 0xf8f7, 0x344b, 0x344b, 0x313, 0x313, 0x1e4c, 0x1e4c
  .short 0x1b6, 0x1b6, 0xfabf, 0xfabf, 0x384, 0x384, 0xfb9e, 0xfb9e, 0x10d7, 0x10d7, 0xcc49, 0xcc49, 0x229b, 0x229b, 0xd4dc, 0xd4dc, 0xffbe, 0xffbe, 0xfc29, 0xfc29, 0x8a, 0x8a, 0xfc35, 0xfc35, 0xfd76, 0xfd76, 0xda34, 0xda34, 0x54e, 0x54e, 0xdaaa, 0xdaaa
  .short 0x39a, 0x39a, 0x591, 0x591, 0xff90, 0xff90, 0x618, 0x618, 0x2373, 0x2373, 0x36cb, 0x36cb, 0xfbb2, 0xfbb2, 0x3bfb, 0x3bfb, 0xfb01, 0xfb01, 0xfa5a, 0xfa5a, 0xfb14, 0xfb14, 0x389, 0x389, 0xced3, 0xced3, 0xc867, 0xc867, 0xcf8e, 0xcf8e, 0x22cc, 0x22cc
  .short 0x590, 0x590, 0xfaf9, 0xfaf9, 0xfca5, 0xfca5, 0xfd82, 0xfd82, 0x36c1, 0x36c1, 0xce84, 0xce84, 0xdef9, 0xdef9, 0xe778, 0xe778, 0xfd8f, 0xfd8f, 0x536, 0x536, 0xfe03, 0xfe03, 0x479, 0x479, 0xe7f8, 0xe7f8, 0x334b, 0x334b, 0xec6e, 0xec6e, 0x2c06, 0x2c06
  .short 0x1cb, 0x1cb, 0x1b, 0x1b, 0xf9e3, 0xf9e3, 0xfb0d, 0xfb0d, 0x11a6, 0x11a6, 0x10a, 0x10a, 0xc3d3, 0xc3d3, 0xcf49, 0xcf49, 0xfd6a, 0xfd6a, 0x470, 0x470, 0xff7f, 0xff7f, 0x617, 0x617, 0xe68c, 0xe68c, 0x2bae, 0x2bae, 0xfb0a, 0xfb0a, 0x3bf2, 0x3bf2
  .short 0x36b, 0x36b, 0xfde8, 0xfde8, 0xfd95, 0xfd95, 0xf9bd, 0xf9bd, 0x21a5, 0x21a5, 0xeb64, 0xeb64, 0xe833, 0xe833, 0xc25d, 0xc25d, 0x2b1, 0x2b1, 0x274, 0x274, 0xfb8e, 0xfb8e, 0x454, 0x454, 0x1a7e, 0x1a7e, 0x1826, 0x1826, 0xd43e, 0xd43e, 0x2a9a, 0x2a9a
  .p2align 6, 0
Lkem_neon_finish_v5:
  .byte 0x0, 0x20, 0x20, 0x40, 0xe0, 0x0, 0x0, 0x20, 0xe0, 0x0, 0x0, 0x20, 0xc0, 0xe0, 0xe0, 0x0, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x2, 0x4, 0x8, 0x10, 0x20, 0x40, 0x80, 0x1, 0x2, 0x4, 0x8, 0x10, 0x20, 0x40, 0x80
  .byte 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x83, 0x2d, 0x83, 0x2d, 0x83, 0x2d, 0x83, 0x2d, 0x83, 0x2d, 0x83, 0x2d, 0x83, 0x2d, 0x83, 0x2d, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x3, 0x3, 0x3, 0x3, 0x3, 0x3, 0x3, 0x3, 0x1, 0xd, 0xff, 0xc, 0xbf, 0x4e, 0xa, 0x0, 0x0, 0xd, 0x0, 0x0, 0xdc, 0xd7, 0x9, 0x0
  .byte 0x3, 0x0, 0x3, 0x0, 0x3, 0x0, 0x3, 0x0, 0x3, 0x0, 0x3, 0x0, 0x3, 0x0, 0x3, 0x0, 0x3, 0x0, 0xfd, 0xff, 0x3, 0x0, 0xfd, 0xff, 0x3, 0x0, 0xfd, 0xff, 0x3, 0x0, 0xfd, 0xff, 0x6, 0x0, 0x0, 0x0, 0xfa, 0xff, 0xff, 0xff, 0x6, 0x0, 0x0, 0x0, 0xfa, 0xff, 0xff, 0xff, 0x0, 0x1, 0x2, 0x3, 0x4, 0x8, 0x9, 0xa, 0xb, 0xc, 0x10, 0x11, 0x12, 0x13, 0x14, 0x18
  .byte 0x4, 0x8, 0x9, 0xa, 0xb, 0xc, 0x10, 0x11, 0x12, 0x13, 0x14, 0x18, 0x19, 0x1a, 0x1b, 0x1c
  .p2align 6, 0
Lkem_neon_finish_m4_factors:
  .short 0xfc00, 0xfc00, 0xfa69, 0xfa69, 0xfee8, 0xfee8, 0x23b, 0x23b, 0xd8a1, 0xd8a1, 0xc8fa, 0xc8fa, 0xf53c, 0xf53c, 0x15f4, 0x15f4, 0xfa03, 0xfa03, 0xfee2, 0xfee2, 0xb3, 0xb3, 0x256, 0x256, 0xc50e, 0xc50e, 0xf501, 0xf501, 0x6e2, 0x6e2, 0x16fe, 0x16fe
  .short 0xe7, 0xe7, 0xf9ef, 0xf9ef, 0xfe1d, 0xfe1d, 0xf9c5, 0xf9c5, 0x8e2, 0x8e2, 0xc44a, 0xc44a, 0xed6e, 0xed6e, 0xc2ac, 0xc2ac, 0x66, 0x66, 0x6, 0x6, 0x188, 0x188, 0x4ae, 0x4ae, 0x3ec, 0x3ec, 0x3b, 0x3b, 0xf13, 0xf13, 0x2e10, 0x2e10
  .short 0xfdfb, 0xfdfb, 0xf9c3, 0xf9c3, 0x439, 0x439, 0xfa21, 0xfa21, 0xec1f, 0xec1f, 0xc298, 0xc298, 0x2990, 0x2990, 0xc636, 0xc636, 0xf989, 0xf989, 0xfe17, 0xfe17, 0x53e, 0x53e, 0xfbb8, 0xfbb8, 0xc05e, 0xc05e, 0xed33, 0xed33, 0x339a, 0x339a, 0xd5dc, 0xd5dc
  .short 0x20b, 0x20b, 0xfac4, 0xfac4, 0x75, 0x75, 0x3da, 0x3da, 0x141c, 0x141c, 0xcc7a, 0xcc7a, 0x480, 0x480, 0x25e9, 0x25e9, 0x3a, 0x3a, 0x622, 0x622, 0x1e4, 0x1e4, 0xfdd1, 0xfdd1, 0x23b, 0x23b, 0x3c5e, 0x3c5e, 0x129c, 0x129c, 0xea82, 0xea82
  .short 0xfc0c, 0xfc0c, 0xfd79, 0xfd79, 0xfb43, 0xfb43, 0xfe31, 0xfe31, 0xd917, 0xd917, 0xe71f, 0xe71f, 0xd15c, 0xd15c, 0xee33, 0xee33, 0xfa8a, 0xfa8a, 0xfa53, 0xfa53, 0x1f6, 0x1f6, 0x269, 0x269, 0xca3f, 0xca3f, 0xc822, 0xc822, 0x134d, 0x134d, 0x17b9, 0x17b9
  .short 0xfd15, 0xfd15, 0x46b, 0x46b, 0x28e, 0x28e, 0xfddb, 0xfddb, 0xe347, 0xe347, 0x2b7d, 0x2b7d, 0x1925, 0x1925, 0xeae4, 0xeae4, 0x2ef, 0x2ef, 0xf0, 0xf0, 0xfc3b, 0xfc3b, 0x522, 0x522, 0x1ce0, 0x1ce0, 0x93a, 0x93a, 0xdae5, 0xdae5, 0x3286, 0x3286
  .short 0xfd3e, 0xfd3e, 0xfd8b, 0xfd8b, 0xffdb, 0xffdb, 0xff3a, 0xff3a, 0xe4db, 0xe4db, 0xe7d1, 0xe7d1, 0xfe94, 0xfe94, 0xf863, 0xf863, 0x17c, 0x17c, 0x19e, 0x19e, 0x1a0, 0x1a0, 0xfdcd, 0xfdcd, 0xe9c, 0xe9c, 0xfeb, 0xfeb, 0xfff, 0xfff, 0xea5a, 0xea5a
  .short 0x3b2, 0x3b2, 0xfeb0, 0xfeb0, 0x547, 0x547, 0xfe04, 0xfe04, 0x2460, 0x2460, 0xf315, 0xf315, 0x33f2, 0x33f2, 0xec78, 0xec78, 0xfc0f, 0xfc0f, 0xfe3d, 0xfe3d, 0xfd9a, 0xfd9a, 0x3af, 0x3af, 0xd934, 0xd934, 0xeea9, 0xeea9, 0xe864, 0xe864, 0x2442, 0x2442
  .short 0xfdec, 0xfdec, 0x2f0, 0x2f0, 0x587, 0x587, 0x5ae, 0x5ae, 0xeb8b, 0xeb8b, 0x1cea, 0x1cea, 0x3668, 0x3668, 0x37e8, 0x37e8, 0x2a1, 0x2a1, 0xfa09, 0xfa09, 0x6a, 0x6a, 0x561, 0x561, 0x19e0, 0x19e0, 0xc549, 0xc549, 0x413, 0x413, 0x34f2, 0x34f2
  .short 0x51, 0x51, 0xfaaa, 0xfaaa, 0xfe28, 0xfe28, 0x53f, 0x53f, 0x31d, 0x31d, 0xcb7a, 0xcb7a, 0xedda, 0xedda, 0x33a3, 0x33a3, 0x4f, 0x4f, 0xfe7d, 0xfe7d, 0x544, 0x544, 0xfd40, 0xfd40, 0x30a, 0x30a, 0xf11f, 0xf11f, 0x33d5, 0x33d5, 0xe4ee, 0xe4ee
  .short 0xf9b8, 0xf9b8, 0x5c0, 0x5c0, 0xfa38, 0xfa38, 0xfb12, 0xfb12, 0xc22c, 0xc22c, 0x3899, 0x3899, 0xc718, 0xc718, 0xcf7a, 0xcf7a, 0xfa5b, 0xfa5b, 0xffab, 0xffab, 0xfffb, 0xfffb, 0x30f, 0x30f, 0xc871, 0xc871, 0xfcbb, 0xfcbb, 0xffcf, 0xffcf, 0x1e1b, 0x1e1b
  .short 0x4c5, 0x4c5, 0xff84, 0xff84, 0x308, 0x308, 0xfea6, 0xfea6, 0x2ef3, 0x2ef3, 0xfb3b, 0xfb3b, 0x1dd6, 0x1dd6, 0xf2b2, 0xf2b2, 0xfe64, 0xfe64, 0xfa8d, 0xfa8d, 0xfb17, 0xfb17, 0x44d, 0x44d, 0xf029, 0xf029, 0xca5d, 0xca5d, 0xcfab, 0xcfab, 0x2a55, 0x2a55
  .short 0xfae6, 0xfae6, 0x77, 0x77, 0x7, 0x7, 0x61f, 0x61f, 0xcdc9, 0xcdc9, 0x493, 0x493, 0x45, 0x45, 0x3c40, 0x3c40, 0x120, 0x120, 0xfb7a, 0xfb7a, 0x38f, 0x38f, 0xfa17, 0xfa17, 0xb13, 0xb13, 0xd37a, 0xd37a, 0x2307, 0x2307, 0xc5d3, 0xc5d3
  .short 0xffa7, 0xffa7, 0xfaa0, 0xfaa0, 0x446, 0x446, 0x1c8, 0x1c8, 0xfc94, 0xfc94, 0xcb18, 0xcb18, 0x2a10, 0x2a10, 0x1188, 0x1188, 0xff57, 0xff57, 0x48d, 0x48d, 0x290, 0x290, 0xfa08, 0xfa08, 0xf980, 0xf980, 0x2ccb, 0x2ccb, 0x1939, 0x1939, 0xc540, 0xc540
  .short 0xfbd3, 0xfbd3, 0xfbee, 0xfbee, 0x2d2, 0x2d2, 0xfddf, 0xfddf, 0xd6e6, 0xd6e6, 0xd7ef, 0xd7ef, 0x1bc3, 0x1bc3, 0xeb0b, 0xeb0b, 0xfb49, 0xfb49, 0xffb9, 0xffb9, 0xff38, 0xff38, 0x54f, 0x54f, 0xd197, 0xd197, 0xfd45, 0xfd45, 0xf84f, 0xf84f, 0x3441, 0x3441
  .short 0xfbb9, 0xfbb9, 0xf9a1, 0xf9a1, 0x437, 0x437, 0xfdf4, 0xfdf4, 0xd5e6, 0xd5e6, 0xc14a, 0xc14a, 0x297d, 0x297d, 0xebda, 0xebda, 0xa5, 0xa5, 0x319, 0x319, 0xfea7, 0xfea7, 0x2fb, 0x2fb, 0x658, 0x658, 0x1e7e, 0x1e7e, 0xf2bc, 0xf2bc, 0x1d56, 0x1d56
  .p2align 6, 0
Lkem_neon_finish_m4:
  .byte 0x0, 0x1, 0x0, 0x1, 0x1, 0x2, 0x1, 0x2, 0x2, 0x3, 0x2, 0x3, 0x3, 0x4, 0x3, 0x4, 0xb, 0x0, 0x7, 0x0, 0xb, 0x0, 0x7, 0x0, 0xb, 0x0, 0x7, 0x0, 0xb, 0x0, 0x7, 0x0, 0x0, 0x78, 0x0, 0x78, 0x0, 0x78, 0x0, 0x78, 0x0, 0x78, 0x0, 0x78, 0x0, 0x78, 0x0, 0x78, 0x1, 0xd, 0xff, 0xc, 0xbf, 0x4e, 0xa, 0x0, 0x0, 0xd, 0x0, 0x0, 0xdc, 0xd7, 0x9, 0x0
  .byte 0x4, 0x5, 0x4, 0x5, 0x5, 0x6, 0x5, 0x6, 0x6, 0x7, 0x6, 0x7, 0x7, 0x8, 0x7, 0x8, 0x8, 0x9, 0x8, 0x9, 0x9, 0xa, 0x9, 0xa, 0xa, 0xb, 0xa, 0xb, 0xb, 0xc, 0xb, 0xc, 0xc, 0xd, 0xc, 0xd, 0xd, 0xe, 0xd, 0xe, 0xe, 0xf, 0xe, 0xf, 0xf, 0xf, 0xf, 0xf, 0x83, 0x2d, 0x83, 0x2d, 0x83, 0x2d, 0x83, 0x2d, 0x83, 0x2d, 0x83, 0x2d, 0x83, 0x2d, 0x83, 0x2d
  .byte 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x2, 0x4, 0x8, 0x10, 0x20, 0x40, 0x80, 0x1, 0x2, 0x4, 0x8, 0x10, 0x20, 0x40, 0x80
  .p2align 6, 0
Lkem_neon_finish_m5_factors:
  .short 0xfc00, 0xfc00, 0xfa69, 0xfa69, 0xfee8, 0xfee8, 0x23b, 0x23b, 0xd8a1, 0xd8a1, 0xc8fa, 0xc8fa, 0xf53c, 0xf53c, 0x15f4, 0x15f4, 0xfa03, 0xfa03, 0xfee2, 0xfee2, 0xb3, 0xb3, 0x256, 0x256, 0xc50e, 0xc50e, 0xf501, 0xf501, 0x6e2, 0x6e2, 0x16fe, 0x16fe
  .short 0xe7, 0xe7, 0xf9ef, 0xf9ef, 0xfe1d, 0xfe1d, 0xf9c5, 0xf9c5, 0x8e2, 0x8e2, 0xc44a, 0xc44a, 0xed6e, 0xed6e, 0xc2ac, 0xc2ac, 0x66, 0x66, 0x6, 0x6, 0x188, 0x188, 0x4ae, 0x4ae, 0x3ec, 0x3ec, 0x3b, 0x3b, 0xf13, 0xf13, 0x2e10, 0x2e10
  .short 0xfdfb, 0xfdfb, 0xf9c3, 0xf9c3, 0x439, 0x439, 0xfa21, 0xfa21, 0xec1f, 0xec1f, 0xc298, 0xc298, 0x2990, 0x2990, 0xc636, 0xc636, 0xf989, 0xf989, 0xfe17, 0xfe17, 0x53e, 0x53e, 0xfbb8, 0xfbb8, 0xc05e, 0xc05e, 0xed33, 0xed33, 0x339a, 0x339a, 0xd5dc, 0xd5dc
  .short 0x20b, 0x20b, 0xfac4, 0xfac4, 0x75, 0x75, 0x3da, 0x3da, 0x141c, 0x141c, 0xcc7a, 0xcc7a, 0x480, 0x480, 0x25e9, 0x25e9, 0x3a, 0x3a, 0x622, 0x622, 0x1e4, 0x1e4, 0xfdd1, 0xfdd1, 0x23b, 0x23b, 0x3c5e, 0x3c5e, 0x129c, 0x129c, 0xea82, 0xea82
  .short 0xfc0c, 0xfc0c, 0xfd79, 0xfd79, 0xfb43, 0xfb43, 0xfe31, 0xfe31, 0xd917, 0xd917, 0xe71f, 0xe71f, 0xd15c, 0xd15c, 0xee33, 0xee33, 0xfa8a, 0xfa8a, 0xfa53, 0xfa53, 0x1f6, 0x1f6, 0x269, 0x269, 0xca3f, 0xca3f, 0xc822, 0xc822, 0x134d, 0x134d, 0x17b9, 0x17b9
  .short 0xfd15, 0xfd15, 0x46b, 0x46b, 0x28e, 0x28e, 0xfddb, 0xfddb, 0xe347, 0xe347, 0x2b7d, 0x2b7d, 0x1925, 0x1925, 0xeae4, 0xeae4, 0x2ef, 0x2ef, 0xf0, 0xf0, 0xfc3b, 0xfc3b, 0x522, 0x522, 0x1ce0, 0x1ce0, 0x93a, 0x93a, 0xdae5, 0xdae5, 0x3286, 0x3286
  .short 0xfd3e, 0xfd3e, 0xfd8b, 0xfd8b, 0xffdb, 0xffdb, 0xff3a, 0xff3a, 0xe4db, 0xe4db, 0xe7d1, 0xe7d1, 0xfe94, 0xfe94, 0xf863, 0xf863, 0x17c, 0x17c, 0x19e, 0x19e, 0x1a0, 0x1a0, 0xfdcd, 0xfdcd, 0xe9c, 0xe9c, 0xfeb, 0xfeb, 0xfff, 0xfff, 0xea5a, 0xea5a
  .short 0x3b2, 0x3b2, 0xfeb0, 0xfeb0, 0x547, 0x547, 0xfe04, 0xfe04, 0x2460, 0x2460, 0xf315, 0xf315, 0x33f2, 0x33f2, 0xec78, 0xec78, 0xfc0f, 0xfc0f, 0xfe3d, 0xfe3d, 0xfd9a, 0xfd9a, 0x3af, 0x3af, 0xd934, 0xd934, 0xeea9, 0xeea9, 0xe864, 0xe864, 0x2442, 0x2442
  .short 0xfdec, 0xfdec, 0x2f0, 0x2f0, 0x587, 0x587, 0x5ae, 0x5ae, 0xeb8b, 0xeb8b, 0x1cea, 0x1cea, 0x3668, 0x3668, 0x37e8, 0x37e8, 0x2a1, 0x2a1, 0xfa09, 0xfa09, 0x6a, 0x6a, 0x561, 0x561, 0x19e0, 0x19e0, 0xc549, 0xc549, 0x413, 0x413, 0x34f2, 0x34f2
  .short 0x51, 0x51, 0xfaaa, 0xfaaa, 0xfe28, 0xfe28, 0x53f, 0x53f, 0x31d, 0x31d, 0xcb7a, 0xcb7a, 0xedda, 0xedda, 0x33a3, 0x33a3, 0x4f, 0x4f, 0xfe7d, 0xfe7d, 0x544, 0x544, 0xfd40, 0xfd40, 0x30a, 0x30a, 0xf11f, 0xf11f, 0x33d5, 0x33d5, 0xe4ee, 0xe4ee
  .short 0xf9b8, 0xf9b8, 0x5c0, 0x5c0, 0xfa38, 0xfa38, 0xfb12, 0xfb12, 0xc22c, 0xc22c, 0x3899, 0x3899, 0xc718, 0xc718, 0xcf7a, 0xcf7a, 0xfa5b, 0xfa5b, 0xffab, 0xffab, 0xfffb, 0xfffb, 0x30f, 0x30f, 0xc871, 0xc871, 0xfcbb, 0xfcbb, 0xffcf, 0xffcf, 0x1e1b, 0x1e1b
  .short 0x4c5, 0x4c5, 0xff84, 0xff84, 0x308, 0x308, 0xfea6, 0xfea6, 0x2ef3, 0x2ef3, 0xfb3b, 0xfb3b, 0x1dd6, 0x1dd6, 0xf2b2, 0xf2b2, 0xfe64, 0xfe64, 0xfa8d, 0xfa8d, 0xfb17, 0xfb17, 0x44d, 0x44d, 0xf029, 0xf029, 0xca5d, 0xca5d, 0xcfab, 0xcfab, 0x2a55, 0x2a55
  .short 0xfae6, 0xfae6, 0x77, 0x77, 0x7, 0x7, 0x61f, 0x61f, 0xcdc9, 0xcdc9, 0x493, 0x493, 0x45, 0x45, 0x3c40, 0x3c40, 0x120, 0x120, 0xfb7a, 0xfb7a, 0x38f, 0x38f, 0xfa17, 0xfa17, 0xb13, 0xb13, 0xd37a, 0xd37a, 0x2307, 0x2307, 0xc5d3, 0xc5d3
  .short 0xffa7, 0xffa7, 0xfaa0, 0xfaa0, 0x446, 0x446, 0x1c8, 0x1c8, 0xfc94, 0xfc94, 0xcb18, 0xcb18, 0x2a10, 0x2a10, 0x1188, 0x1188, 0xff57, 0xff57, 0x48d, 0x48d, 0x290, 0x290, 0xfa08, 0xfa08, 0xf980, 0xf980, 0x2ccb, 0x2ccb, 0x1939, 0x1939, 0xc540, 0xc540
  .short 0xfbd3, 0xfbd3, 0xfbee, 0xfbee, 0x2d2, 0x2d2, 0xfddf, 0xfddf, 0xd6e6, 0xd6e6, 0xd7ef, 0xd7ef, 0x1bc3, 0x1bc3, 0xeb0b, 0xeb0b, 0xfb49, 0xfb49, 0xffb9, 0xffb9, 0xff38, 0xff38, 0x54f, 0x54f, 0xd197, 0xd197, 0xfd45, 0xfd45, 0xf84f, 0xf84f, 0x3441, 0x3441
  .short 0xfbb9, 0xfbb9, 0xf9a1, 0xf9a1, 0x437, 0x437, 0xfdf4, 0xfdf4, 0xd5e6, 0xd5e6, 0xc14a, 0xc14a, 0x297d, 0x297d, 0xebda, 0xebda, 0xa5, 0xa5, 0x319, 0x319, 0xfea7, 0xfea7, 0x2fb, 0x2fb, 0x658, 0x658, 0x1e7e, 0x1e7e, 0xf2bc, 0xf2bc, 0x1d56, 0x1d56
  .p2align 6, 0
Lkem_neon_finish_m5:
  .byte 0x0, 0x1, 0x0, 0x1, 0x1, 0x2, 0x1, 0x2, 0x2, 0x3, 0x3, 0x4, 0x3, 0x4, 0x4, 0x5, 0xa, 0x0, 0x5, 0x0, 0x8, 0x0, 0x3, 0x0, 0x6, 0x0, 0x9, 0x0, 0x4, 0x0, 0x7, 0x0, 0x0, 0x7c, 0x0, 0x7c, 0x0, 0x7c, 0x0, 0x7c, 0x0, 0x7c, 0x0, 0x7c, 0x0, 0x7c, 0x0, 0x7c, 0x1, 0xd, 0xff, 0xc, 0xbf, 0x4e, 0xa, 0x0, 0x0, 0xd, 0x0, 0x0, 0xdc, 0xd7, 0x9, 0x0
  .byte 0x5, 0x6, 0x5, 0x6, 0x6, 0x7, 0x6, 0x7, 0x7, 0x8, 0x8, 0x9, 0x8, 0x9, 0x9, 0xa, 0x6, 0x7, 0x6, 0x7, 0x7, 0x8, 0x7, 0x8, 0x8, 0x9, 0x9, 0xa, 0x9, 0xa, 0xa, 0xb, 0xb, 0xc, 0xb, 0xc, 0xc, 0xd, 0xc, 0xd, 0xd, 0xe, 0xe, 0xf, 0xe, 0xf, 0xf, 0xf, 0x83, 0x2d, 0x83, 0x2d, 0x83, 0x2d, 0x83, 0x2d, 0x83, 0x2d, 0x83, 0x2d, 0x83, 0x2d, 0x83, 0x2d
  .byte 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x2, 0x4, 0x8, 0x10, 0x20, 0x40, 0x80, 0x1, 0x2, 0x4, 0x8, 0x10, 0x20, 0x40, 0x80
  .p2align 6, 0
Lkem_neon_key_row2:
  .byte 0x1, 0xd, 0xff, 0xc, 0xbf, 0x4e, 0xa, 0x0, 0x0, 0xd, 0x0, 0x0, 0xdc, 0xd7, 0x9, 0x0, 0x1, 0xd, 0x1, 0xd, 0x1, 0xd, 0x1, 0xd, 0x1, 0xd, 0x1, 0xd, 0x1, 0xd, 0x1, 0xd, 0x0, 0x1, 0x10, 0x2, 0x3, 0x12, 0x4, 0x5, 0x14, 0x6, 0x7, 0x16, 0x8, 0x9, 0x18, 0xa, 0x14, 0x6, 0x7, 0x16, 0x8, 0x9, 0x18, 0xa, 0xb, 0x1a, 0xc, 0xd, 0x1c, 0xe, 0xf, 0x1e
  .p2align 6, 0
Lkem_neon_key_row3:
  .byte 0x1, 0xd, 0xff, 0xc, 0xbf, 0x4e, 0xa, 0x0, 0x0, 0xd, 0x0, 0x0, 0xdc, 0xd7, 0x9, 0x0, 0x1, 0xd, 0x1, 0xd, 0x1, 0xd, 0x1, 0xd, 0x1, 0xd, 0x1, 0xd, 0x1, 0xd, 0x1, 0xd, 0x0, 0x1, 0x10, 0x2, 0x3, 0x12, 0x4, 0x5, 0x14, 0x6, 0x7, 0x16, 0x8, 0x9, 0x18, 0xa, 0x14, 0x6, 0x7, 0x16, 0x8, 0x9, 0x18, 0xa, 0xb, 0x1a, 0xc, 0xd, 0x1c, 0xe, 0xf, 0x1e
  .p2align 6, 0
Lkem_neon_key_row4:
  .byte 0x1, 0xd, 0xff, 0xc, 0xbf, 0x4e, 0xa, 0x0, 0x0, 0xd, 0x0, 0x0, 0xdc, 0xd7, 0x9, 0x0, 0x1, 0xd, 0x1, 0xd, 0x1, 0xd, 0x1, 0xd, 0x1, 0xd, 0x1, 0xd, 0x1, 0xd, 0x1, 0xd, 0x0, 0x1, 0x10, 0x2, 0x3, 0x12, 0x4, 0x5, 0x14, 0x6, 0x7, 0x16, 0x8, 0x9, 0x18, 0xa, 0x14, 0x6, 0x7, 0x16, 0x8, 0x9, 0x18, 0xa, 0xb, 0x1a, 0xc, 0xd, 0x1c, 0xe, 0xf, 0x1e
  .p2align 6, 0
Lkem_neon_pack12:
  .byte 0x1, 0xd, 0xff, 0xc, 0xbf, 0x4e, 0xa, 0x0, 0x0, 0xd, 0x0, 0x0, 0xdc, 0xd7, 0x9, 0x0, 0x1, 0xd, 0x1, 0xd, 0x1, 0xd, 0x1, 0xd, 0x1, 0xd, 0x1, 0xd, 0x1, 0xd, 0x1, 0xd, 0x0, 0x1, 0x10, 0x2, 0x3, 0x12, 0x4, 0x5, 0x14, 0x6, 0x7, 0x16, 0x8, 0x9, 0x18, 0xa, 0x14, 0x6, 0x7, 0x16, 0x8, 0x9, 0x18, 0xa, 0xb, 0x1a, 0xc, 0xd, 0x1c, 0xe, 0xf, 0x1e
  .p2align 6, 0
Lkem_neon_unpack12:
  .byte 0x1, 0xd, 0x1, 0xd, 0x1, 0xd, 0x1, 0xd, 0x1, 0xd, 0x1, 0xd, 0x1, 0xd, 0x1, 0xd, 0x0, 0x1, 0x1, 0x2, 0x3, 0x4, 0x4, 0x5, 0x6, 0x7, 0x7, 0x8, 0x9, 0xa, 0xa, 0xb, 0x0, 0x0, 0xfc, 0xff, 0x0, 0x0, 0xfc, 0xff, 0x0, 0x0, 0xfc, 0xff, 0x0, 0x0, 0xfc, 0xff, 0xc, 0xd, 0xd, 0xe, 0xf, 0x10, 0x10, 0x11, 0x12, 0x13, 0x13, 0x14, 0x15, 0x16, 0x16, 0x17
  .byte 0x8, 0x9, 0x9, 0xa, 0xb, 0xc, 0xc, 0xd, 0xe, 0xf, 0xf, 0x10, 0x11, 0x12, 0x12, 0x13, 0x4, 0x5, 0x5, 0x6, 0x7, 0x8, 0x8, 0x9, 0xa, 0xb, 0xb, 0xc, 0xd, 0xe, 0xe, 0xf
  .p2align 6, 0
Lkem_neon_kept:
  .byte 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x2, 0x3, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x2, 0x3, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff
  .byte 0x4, 0x5, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x4, 0x5, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x2, 0x3, 0x4, 0x5, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x2, 0x3, 0x4, 0x5, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff
  .byte 0x6, 0x7, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x6, 0x7, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x2, 0x3, 0x6, 0x7, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x2, 0x3, 0x6, 0x7, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff
  .byte 0x4, 0x5, 0x6, 0x7, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x4, 0x5, 0x6, 0x7, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x2, 0x3, 0x4, 0x5, 0x6, 0x7, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x2, 0x3, 0x4, 0x5, 0x6, 0x7, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff
  .byte 0x8, 0x9, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x8, 0x9, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x2, 0x3, 0x8, 0x9, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x2, 0x3, 0x8, 0x9, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff
  .byte 0x4, 0x5, 0x8, 0x9, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x4, 0x5, 0x8, 0x9, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x2, 0x3, 0x4, 0x5, 0x8, 0x9, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x2, 0x3, 0x4, 0x5, 0x8, 0x9, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff
  .byte 0x6, 0x7, 0x8, 0x9, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x6, 0x7, 0x8, 0x9, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x2, 0x3, 0x6, 0x7, 0x8, 0x9, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x2, 0x3, 0x6, 0x7, 0x8, 0x9, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff
  .byte 0x4, 0x5, 0x6, 0x7, 0x8, 0x9, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x4, 0x5, 0x6, 0x7, 0x8, 0x9, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x2, 0x3, 0x4, 0x5, 0x6, 0x7, 0x8, 0x9, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x2, 0x3, 0x4, 0x5, 0x6, 0x7, 0x8, 0x9, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff
  .byte 0xa, 0xb, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0xa, 0xb, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x2, 0x3, 0xa, 0xb, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x2, 0x3, 0xa, 0xb, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff
  .byte 0x4, 0x5, 0xa, 0xb, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x4, 0x5, 0xa, 0xb, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x2, 0x3, 0x4, 0x5, 0xa, 0xb, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x2, 0x3, 0x4, 0x5, 0xa, 0xb, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff
  .byte 0x6, 0x7, 0xa, 0xb, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x6, 0x7, 0xa, 0xb, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x2, 0x3, 0x6, 0x7, 0xa, 0xb, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x2, 0x3, 0x6, 0x7, 0xa, 0xb, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff
  .byte 0x4, 0x5, 0x6, 0x7, 0xa, 0xb, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x4, 0x5, 0x6, 0x7, 0xa, 0xb, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x2, 0x3, 0x4, 0x5, 0x6, 0x7, 0xa, 0xb, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x2, 0x3, 0x4, 0x5, 0x6, 0x7, 0xa, 0xb, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff
  .byte 0x8, 0x9, 0xa, 0xb, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x8, 0x9, 0xa, 0xb, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x2, 0x3, 0x8, 0x9, 0xa, 0xb, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x2, 0x3, 0x8, 0x9, 0xa, 0xb, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff
  .byte 0x4, 0x5, 0x8, 0x9, 0xa, 0xb, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x4, 0x5, 0x8, 0x9, 0xa, 0xb, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x2, 0x3, 0x4, 0x5, 0x8, 0x9, 0xa, 0xb, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x2, 0x3, 0x4, 0x5, 0x8, 0x9, 0xa, 0xb, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff
  .byte 0x6, 0x7, 0x8, 0x9, 0xa, 0xb, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x6, 0x7, 0x8, 0x9, 0xa, 0xb, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x2, 0x3, 0x6, 0x7, 0x8, 0x9, 0xa, 0xb, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x2, 0x3, 0x6, 0x7, 0x8, 0x9, 0xa, 0xb, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff
  .byte 0x4, 0x5, 0x6, 0x7, 0x8, 0x9, 0xa, 0xb, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x4, 0x5, 0x6, 0x7, 0x8, 0x9, 0xa, 0xb, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x2, 0x3, 0x4, 0x5, 0x6, 0x7, 0x8, 0x9, 0xa, 0xb, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x2, 0x3, 0x4, 0x5, 0x6, 0x7, 0x8, 0x9, 0xa, 0xb, 0xff, 0xff, 0xff, 0xff
  .byte 0xc, 0xd, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0xc, 0xd, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x2, 0x3, 0xc, 0xd, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x2, 0x3, 0xc, 0xd, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff
  .byte 0x4, 0x5, 0xc, 0xd, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x4, 0x5, 0xc, 0xd, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x2, 0x3, 0x4, 0x5, 0xc, 0xd, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x2, 0x3, 0x4, 0x5, 0xc, 0xd, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff
  .byte 0x6, 0x7, 0xc, 0xd, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x6, 0x7, 0xc, 0xd, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x2, 0x3, 0x6, 0x7, 0xc, 0xd, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x2, 0x3, 0x6, 0x7, 0xc, 0xd, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff
  .byte 0x4, 0x5, 0x6, 0x7, 0xc, 0xd, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x4, 0x5, 0x6, 0x7, 0xc, 0xd, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x2, 0x3, 0x4, 0x5, 0x6, 0x7, 0xc, 0xd, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x2, 0x3, 0x4, 0x5, 0x6, 0x7, 0xc, 0xd, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff
  .byte 0x8, 0x9, 0xc, 0xd, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x8, 0x9, 0xc, 0xd, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x2, 0x3, 0x8, 0x9, 0xc, 0xd, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x2, 0x3, 0x8, 0x9, 0xc, 0xd, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff
  .byte 0x4, 0x5, 0x8, 0x9, 0xc, 0xd, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x4, 0x5, 0x8, 0x9, 0xc, 0xd, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x2, 0x3, 0x4, 0x5, 0x8, 0x9, 0xc, 0xd, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x2, 0x3, 0x4, 0x5, 0x8, 0x9, 0xc, 0xd, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff
  .byte 0x6, 0x7, 0x8, 0x9, 0xc, 0xd, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x6, 0x7, 0x8, 0x9, 0xc, 0xd, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x2, 0x3, 0x6, 0x7, 0x8, 0x9, 0xc, 0xd, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x2, 0x3, 0x6, 0x7, 0x8, 0x9, 0xc, 0xd, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff
  .byte 0x4, 0x5, 0x6, 0x7, 0x8, 0x9, 0xc, 0xd, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x4, 0x5, 0x6, 0x7, 0x8, 0x9, 0xc, 0xd, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x2, 0x3, 0x4, 0x5, 0x6, 0x7, 0x8, 0x9, 0xc, 0xd, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x2, 0x3, 0x4, 0x5, 0x6, 0x7, 0x8, 0x9, 0xc, 0xd, 0xff, 0xff, 0xff, 0xff
  .byte 0xa, 0xb, 0xc, 0xd, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0xa, 0xb, 0xc, 0xd, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x2, 0x3, 0xa, 0xb, 0xc, 0xd, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x2, 0x3, 0xa, 0xb, 0xc, 0xd, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff
  .byte 0x4, 0x5, 0xa, 0xb, 0xc, 0xd, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x4, 0x5, 0xa, 0xb, 0xc, 0xd, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x2, 0x3, 0x4, 0x5, 0xa, 0xb, 0xc, 0xd, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x2, 0x3, 0x4, 0x5, 0xa, 0xb, 0xc, 0xd, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff
  .byte 0x6, 0x7, 0xa, 0xb, 0xc, 0xd, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x6, 0x7, 0xa, 0xb, 0xc, 0xd, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x2, 0x3, 0x6, 0x7, 0xa, 0xb, 0xc, 0xd, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x2, 0x3, 0x6, 0x7, 0xa, 0xb, 0xc, 0xd, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff
  .byte 0x4, 0x5, 0x6, 0x7, 0xa, 0xb, 0xc, 0xd, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x4, 0x5, 0x6, 0x7, 0xa, 0xb, 0xc, 0xd, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x2, 0x3, 0x4, 0x5, 0x6, 0x7, 0xa, 0xb, 0xc, 0xd, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x2, 0x3, 0x4, 0x5, 0x6, 0x7, 0xa, 0xb, 0xc, 0xd, 0xff, 0xff, 0xff, 0xff
  .byte 0x8, 0x9, 0xa, 0xb, 0xc, 0xd, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x8, 0x9, 0xa, 0xb, 0xc, 0xd, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x2, 0x3, 0x8, 0x9, 0xa, 0xb, 0xc, 0xd, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x2, 0x3, 0x8, 0x9, 0xa, 0xb, 0xc, 0xd, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff
  .byte 0x4, 0x5, 0x8, 0x9, 0xa, 0xb, 0xc, 0xd, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x4, 0x5, 0x8, 0x9, 0xa, 0xb, 0xc, 0xd, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x2, 0x3, 0x4, 0x5, 0x8, 0x9, 0xa, 0xb, 0xc, 0xd, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x2, 0x3, 0x4, 0x5, 0x8, 0x9, 0xa, 0xb, 0xc, 0xd, 0xff, 0xff, 0xff, 0xff
  .byte 0x6, 0x7, 0x8, 0x9, 0xa, 0xb, 0xc, 0xd, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x6, 0x7, 0x8, 0x9, 0xa, 0xb, 0xc, 0xd, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x2, 0x3, 0x6, 0x7, 0x8, 0x9, 0xa, 0xb, 0xc, 0xd, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x2, 0x3, 0x6, 0x7, 0x8, 0x9, 0xa, 0xb, 0xc, 0xd, 0xff, 0xff, 0xff, 0xff
  .byte 0x4, 0x5, 0x6, 0x7, 0x8, 0x9, 0xa, 0xb, 0xc, 0xd, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x4, 0x5, 0x6, 0x7, 0x8, 0x9, 0xa, 0xb, 0xc, 0xd, 0xff, 0xff, 0xff, 0xff, 0x2, 0x3, 0x4, 0x5, 0x6, 0x7, 0x8, 0x9, 0xa, 0xb, 0xc, 0xd, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x2, 0x3, 0x4, 0x5, 0x6, 0x7, 0x8, 0x9, 0xa, 0xb, 0xc, 0xd, 0xff, 0xff
  .byte 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x2, 0x3, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x2, 0x3, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff
  .byte 0x4, 0x5, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x4, 0x5, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x2, 0x3, 0x4, 0x5, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x2, 0x3, 0x4, 0x5, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff
  .byte 0x6, 0x7, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x6, 0x7, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x2, 0x3, 0x6, 0x7, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x2, 0x3, 0x6, 0x7, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff
  .byte 0x4, 0x5, 0x6, 0x7, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x4, 0x5, 0x6, 0x7, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x2, 0x3, 0x4, 0x5, 0x6, 0x7, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x2, 0x3, 0x4, 0x5, 0x6, 0x7, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff
  .byte 0x8, 0x9, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x8, 0x9, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x2, 0x3, 0x8, 0x9, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x2, 0x3, 0x8, 0x9, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff
  .byte 0x4, 0x5, 0x8, 0x9, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x4, 0x5, 0x8, 0x9, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x2, 0x3, 0x4, 0x5, 0x8, 0x9, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x2, 0x3, 0x4, 0x5, 0x8, 0x9, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff
  .byte 0x6, 0x7, 0x8, 0x9, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x6, 0x7, 0x8, 0x9, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x2, 0x3, 0x6, 0x7, 0x8, 0x9, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x2, 0x3, 0x6, 0x7, 0x8, 0x9, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff
  .byte 0x4, 0x5, 0x6, 0x7, 0x8, 0x9, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x4, 0x5, 0x6, 0x7, 0x8, 0x9, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x2, 0x3, 0x4, 0x5, 0x6, 0x7, 0x8, 0x9, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x2, 0x3, 0x4, 0x5, 0x6, 0x7, 0x8, 0x9, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff
  .byte 0xa, 0xb, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0xa, 0xb, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x2, 0x3, 0xa, 0xb, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x2, 0x3, 0xa, 0xb, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff
  .byte 0x4, 0x5, 0xa, 0xb, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x4, 0x5, 0xa, 0xb, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x2, 0x3, 0x4, 0x5, 0xa, 0xb, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x2, 0x3, 0x4, 0x5, 0xa, 0xb, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff
  .byte 0x6, 0x7, 0xa, 0xb, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x6, 0x7, 0xa, 0xb, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x2, 0x3, 0x6, 0x7, 0xa, 0xb, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x2, 0x3, 0x6, 0x7, 0xa, 0xb, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff
  .byte 0x4, 0x5, 0x6, 0x7, 0xa, 0xb, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x4, 0x5, 0x6, 0x7, 0xa, 0xb, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x2, 0x3, 0x4, 0x5, 0x6, 0x7, 0xa, 0xb, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x2, 0x3, 0x4, 0x5, 0x6, 0x7, 0xa, 0xb, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff
  .byte 0x8, 0x9, 0xa, 0xb, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x8, 0x9, 0xa, 0xb, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x2, 0x3, 0x8, 0x9, 0xa, 0xb, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x2, 0x3, 0x8, 0x9, 0xa, 0xb, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff
  .byte 0x4, 0x5, 0x8, 0x9, 0xa, 0xb, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x4, 0x5, 0x8, 0x9, 0xa, 0xb, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x2, 0x3, 0x4, 0x5, 0x8, 0x9, 0xa, 0xb, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x2, 0x3, 0x4, 0x5, 0x8, 0x9, 0xa, 0xb, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff
  .byte 0x6, 0x7, 0x8, 0x9, 0xa, 0xb, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x6, 0x7, 0x8, 0x9, 0xa, 0xb, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x2, 0x3, 0x6, 0x7, 0x8, 0x9, 0xa, 0xb, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x2, 0x3, 0x6, 0x7, 0x8, 0x9, 0xa, 0xb, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff
  .byte 0x4, 0x5, 0x6, 0x7, 0x8, 0x9, 0xa, 0xb, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x4, 0x5, 0x6, 0x7, 0x8, 0x9, 0xa, 0xb, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0x2, 0x3, 0x4, 0x5, 0x6, 0x7, 0x8, 0x9, 0xa, 0xb, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x2, 0x3, 0x4, 0x5, 0x6, 0x7, 0x8, 0x9, 0xa, 0xb, 0xe, 0xf, 0xff, 0xff
  .byte 0xc, 0xd, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0xc, 0xd, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x2, 0x3, 0xc, 0xd, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x2, 0x3, 0xc, 0xd, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff
  .byte 0x4, 0x5, 0xc, 0xd, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x4, 0x5, 0xc, 0xd, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x2, 0x3, 0x4, 0x5, 0xc, 0xd, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x2, 0x3, 0x4, 0x5, 0xc, 0xd, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff
  .byte 0x6, 0x7, 0xc, 0xd, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x6, 0x7, 0xc, 0xd, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x2, 0x3, 0x6, 0x7, 0xc, 0xd, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x2, 0x3, 0x6, 0x7, 0xc, 0xd, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff
  .byte 0x4, 0x5, 0x6, 0x7, 0xc, 0xd, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x4, 0x5, 0x6, 0x7, 0xc, 0xd, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x2, 0x3, 0x4, 0x5, 0x6, 0x7, 0xc, 0xd, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x2, 0x3, 0x4, 0x5, 0x6, 0x7, 0xc, 0xd, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff
  .byte 0x8, 0x9, 0xc, 0xd, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x8, 0x9, 0xc, 0xd, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x2, 0x3, 0x8, 0x9, 0xc, 0xd, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x2, 0x3, 0x8, 0x9, 0xc, 0xd, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff
  .byte 0x4, 0x5, 0x8, 0x9, 0xc, 0xd, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x4, 0x5, 0x8, 0x9, 0xc, 0xd, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x2, 0x3, 0x4, 0x5, 0x8, 0x9, 0xc, 0xd, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x2, 0x3, 0x4, 0x5, 0x8, 0x9, 0xc, 0xd, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff
  .byte 0x6, 0x7, 0x8, 0x9, 0xc, 0xd, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x6, 0x7, 0x8, 0x9, 0xc, 0xd, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x2, 0x3, 0x6, 0x7, 0x8, 0x9, 0xc, 0xd, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x2, 0x3, 0x6, 0x7, 0x8, 0x9, 0xc, 0xd, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff
  .byte 0x4, 0x5, 0x6, 0x7, 0x8, 0x9, 0xc, 0xd, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x4, 0x5, 0x6, 0x7, 0x8, 0x9, 0xc, 0xd, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0x2, 0x3, 0x4, 0x5, 0x6, 0x7, 0x8, 0x9, 0xc, 0xd, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x2, 0x3, 0x4, 0x5, 0x6, 0x7, 0x8, 0x9, 0xc, 0xd, 0xe, 0xf, 0xff, 0xff
  .byte 0xa, 0xb, 0xc, 0xd, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0xa, 0xb, 0xc, 0xd, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x2, 0x3, 0xa, 0xb, 0xc, 0xd, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x2, 0x3, 0xa, 0xb, 0xc, 0xd, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff
  .byte 0x4, 0x5, 0xa, 0xb, 0xc, 0xd, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x4, 0x5, 0xa, 0xb, 0xc, 0xd, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x2, 0x3, 0x4, 0x5, 0xa, 0xb, 0xc, 0xd, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x2, 0x3, 0x4, 0x5, 0xa, 0xb, 0xc, 0xd, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff
  .byte 0x6, 0x7, 0xa, 0xb, 0xc, 0xd, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x6, 0x7, 0xa, 0xb, 0xc, 0xd, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x2, 0x3, 0x6, 0x7, 0xa, 0xb, 0xc, 0xd, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x2, 0x3, 0x6, 0x7, 0xa, 0xb, 0xc, 0xd, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff
  .byte 0x4, 0x5, 0x6, 0x7, 0xa, 0xb, 0xc, 0xd, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x4, 0x5, 0x6, 0x7, 0xa, 0xb, 0xc, 0xd, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0x2, 0x3, 0x4, 0x5, 0x6, 0x7, 0xa, 0xb, 0xc, 0xd, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x2, 0x3, 0x4, 0x5, 0x6, 0x7, 0xa, 0xb, 0xc, 0xd, 0xe, 0xf, 0xff, 0xff
  .byte 0x8, 0x9, 0xa, 0xb, 0xc, 0xd, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x8, 0x9, 0xa, 0xb, 0xc, 0xd, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x2, 0x3, 0x8, 0x9, 0xa, 0xb, 0xc, 0xd, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x2, 0x3, 0x8, 0x9, 0xa, 0xb, 0xc, 0xd, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff
  .byte 0x4, 0x5, 0x8, 0x9, 0xa, 0xb, 0xc, 0xd, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x4, 0x5, 0x8, 0x9, 0xa, 0xb, 0xc, 0xd, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0x2, 0x3, 0x4, 0x5, 0x8, 0x9, 0xa, 0xb, 0xc, 0xd, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x2, 0x3, 0x4, 0x5, 0x8, 0x9, 0xa, 0xb, 0xc, 0xd, 0xe, 0xf, 0xff, 0xff
  .byte 0x6, 0x7, 0x8, 0x9, 0xa, 0xb, 0xc, 0xd, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x6, 0x7, 0x8, 0x9, 0xa, 0xb, 0xc, 0xd, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0x2, 0x3, 0x6, 0x7, 0x8, 0x9, 0xa, 0xb, 0xc, 0xd, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x2, 0x3, 0x6, 0x7, 0x8, 0x9, 0xa, 0xb, 0xc, 0xd, 0xe, 0xf, 0xff, 0xff
  .byte 0x4, 0x5, 0x6, 0x7, 0x8, 0x9, 0xa, 0xb, 0xc, 0xd, 0xe, 0xf, 0xff, 0xff, 0xff, 0xff, 0x0, 0x1, 0x4, 0x5, 0x6, 0x7, 0x8, 0x9, 0xa, 0xb, 0xc, 0xd, 0xe, 0xf, 0xff, 0xff, 0x2, 0x3, 0x4, 0x5, 0x6, 0x7, 0x8, 0x9, 0xa, 0xb, 0xc, 0xd, 0xe, 0xf, 0xff, 0xff, 0x0, 0x1, 0x2, 0x3, 0x4, 0x5, 0x6, 0x7, 0x8, 0x9, 0xa, 0xb, 0xc, 0xd, 0xe, 0xf
  .p2align 6, 0
Lkem_neon_sample:
  .byte 0x1, 0xd, 0x1, 0xd, 0x1, 0xd, 0x1, 0xd, 0x1, 0xd, 0x1, 0xd, 0x1, 0xd, 0x1, 0xd, 0x1, 0x2, 0x4, 0x8, 0x10, 0x20, 0x40, 0x80, 0x1, 0x2, 0x4, 0x8, 0x10, 0x20, 0x40, 0x80, 0x0, 0x1, 0x1, 0x2, 0x3, 0x4, 0x4, 0x5, 0x6, 0x7, 0x7, 0x8, 0x9, 0xa, 0xa, 0xb, 0x0, 0x0, 0xfc, 0xff, 0x0, 0x0, 0xfc, 0xff, 0x0, 0x0, 0xfc, 0xff, 0x0, 0x0, 0xfc, 0xff
FASTP_TEXT
