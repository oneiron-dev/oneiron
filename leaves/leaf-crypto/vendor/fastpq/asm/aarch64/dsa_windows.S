#include "fastp_asm_a64.h"
/* Written by gen/main.py.
 * ML-DSA on Neon. */

FASTP_TEXT fastpq_dsa_windows2_neon
/* The packed numbers are p = eta - s. Of the five parts of 128 bytes, the third and fourth are complements of the first two. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_windows2_neon
  ld1 {v1.16b, v2.16b, v3.16b, v4.16b}, [x1], #64
  FASTP_ADR x7, Ldsa_windows_index3
  ld1 {v5.16b, v6.16b}, [x1]
  ldr q24, [x7, #16]
  movi v0.16b, #7
  ldr q30, [x7, #48]
  ldr q27, [x7, #64]
  ldr q16, [x7, #16]
  ldr q19, [x7]
  ldr q31, [x7]
  tbl v21.16b, {v4.16b, v5.16b}, v24.16b
  tbl v30.16b, {v1.16b, v2.16b}, v30.16b
  FASTP_ADR x11, Ldsa_windows_shifts3
  ldr q20, [x11]
  movi v17.16b, #4
  ldr q22, [x7, #32]
  ushl v28.8h, v30.8h, v20.8h
  tbl v22.16b, {v1.16b, v2.16b}, v22.16b
  ldr q26, [x7, #32]
  tbl v7.16b, {v1.16b, v2.16b}, v27.16b
  tbl v18.16b, {v4.16b, v5.16b}, v26.16b
  tbl v26.16b, {v1.16b, v2.16b}, v16.16b
  movi v23.2d, #0
  ushl v22.8h, v22.8h, v20.8h
  ldr q29, [x7, #80]
  tbl v24.16b, {v1.16b, v2.16b}, v29.16b
  ushl v26.8h, v26.8h, v20.8h
  uzp1 v25.16b, v22.16b, v28.16b
  tbl v28.16b, {v4.16b, v5.16b}, v31.16b
  tbl v19.16b, {v1.16b, v2.16b}, v19.16b
  ushl v19.8h, v19.8h, v20.8h
  uzp1 v26.16b, v19.16b, v26.16b
  ushl v28.8h, v28.8h, v20.8h
  ushl v21.8h, v21.8h, v20.8h
  uzp1 v21.16b, v28.16b, v21.16b
  ushl v22.8h, v24.8h, v20.8h
  ldr q19, [x7, #48]
  tbl v1.16b, {v4.16b, v5.16b}, v19.16b
  ushl v30.8h, v1.8h, v20.8h
  ldr q16, [x7, #112]
  ushl v7.8h, v7.8h, v20.8h
  and v26.16b, v26.16b, v0.16b
  ushl v24.8h, v18.8h, v20.8h
  ldr q1, [x7, #80]
  tbl v1.16b, {v4.16b, v5.16b}, v1.16b
  uzp1 v31.16b, v24.16b, v30.16b
  and v19.16b, v31.16b, v0.16b
  and v27.16b, v25.16b, v0.16b
  sub v18.16b, v17.16b, v27.16b
  umax v29.16b, v27.16b, v19.16b
  sli v27.16b, v19.16b, #4
  ldr q24, [x7, #112]
  sub v28.16b, v17.16b, v26.16b
  sli v19.16b, v18.16b, #4
  and v21.16b, v21.16b, v0.16b
  uzp1 v7.16b, v7.16b, v22.16b
  and v30.16b, v7.16b, v0.16b
  umax v25.16b, v26.16b, v21.16b
  cmhi v25.16b, v25.16b, v17.16b
  sli v26.16b, v21.16b, #4
  sli v21.16b, v28.16b, #4
  cmhi v29.16b, v29.16b, v17.16b
  orr v22.16b, v23.16b, v25.16b
  tbl v7.16b, {v5.16b, v6.16b}, v16.16b
  movi v25.16b, #68
  ldr q18, [x7, #96]
  tbl v18.16b, {v5.16b, v6.16b}, v18.16b
  ldr q28, [x7, #64]
  sub v16.16b, v25.16b, v27.16b
  tbl v31.16b, {v4.16b, v5.16b}, v28.16b
  sub v28.16b, v25.16b, v19.16b
  str q28, [x0, #400]
  str q21, [x0, #128]
  sub v21.16b, v25.16b, v21.16b
  ushl v7.8h, v7.8h, v20.8h
  sub v23.16b, v25.16b, v26.16b
  ushl v1.8h, v1.8h, v20.8h
  str q23, [x0, #256]
  ushl v23.8h, v18.8h, v20.8h
  ushl v31.8h, v31.8h, v20.8h
  str q26, [x0, #512]
  tbl v24.16b, {v2.16b, v3.16b}, v24.16b
  str q26, [x0]
  uzp1 v31.16b, v31.16b, v1.16b
  ldr q18, [x7, #144]
  and v1.16b, v31.16b, v0.16b
  umax v31.16b, v30.16b, v1.16b
  sub v26.16b, v17.16b, v30.16b
  orr v22.16b, v22.16b, v29.16b
  sli v30.16b, v1.16b, #4
  sli v1.16b, v26.16b, #4
  uzp1 v7.16b, v23.16b, v7.16b
  str q1, [x0, #160]
  ldr q26, [x7, #96]
  tbl v23.16b, {v2.16b, v3.16b}, v26.16b
  str q21, [x0, #384]
  ushl v24.8h, v24.8h, v20.8h
  tbl v26.16b, {v5.16b, v6.16b}, v18.16b
  ldr q18, [x7, #128]
  str q19, [x0, #144]
  cmhi v31.16b, v31.16b, v17.16b
  and v7.16b, v7.16b, v0.16b
  sub v19.16b, v25.16b, v30.16b
  ushl v21.8h, v23.8h, v20.8h
  uzp1 v24.16b, v21.16b, v24.16b
  str q27, [x0, #528]
  str q19, [x0, #288]
  tbl v18.16b, {v2.16b, v3.16b}, v18.16b
  str q27, [x0, #16]
  ldr q28, [x7, #144]
  tbl v29.16b, {v2.16b, v3.16b}, v28.16b
  and v19.16b, v24.16b, v0.16b
  ushl v27.8h, v18.8h, v20.8h
  sub v23.16b, v17.16b, v19.16b
  ldr q28, [x7, #176]
  ldr q24, [x7, #160]
  tbl v28.16b, {v3.16b, v4.16b}, v28.16b
  ldr q18, [x7, #128]
  str q16, [x0, #272]
  tbl v21.16b, {v5.16b, v6.16b}, v18.16b
  ushl v29.8h, v29.8h, v20.8h
  uzp1 v27.16b, v27.16b, v29.16b
  orr v22.16b, v22.16b, v31.16b
  umax v16.16b, v19.16b, v7.16b
  ushl v21.8h, v21.8h, v20.8h
  tbl v31.16b, {v5.16b, v6.16b}, v24.16b
  sli v19.16b, v7.16b, #4
  str q19, [x0, #48]
  sli v7.16b, v23.16b, #4
  sub v5.16b, v25.16b, v19.16b
  and v27.16b, v27.16b, v0.16b
  sub v18.16b, v17.16b, v27.16b
  str q19, [x0, #560]
  ldr q19, [x7, #160]
  str q30, [x0, #32]
  tbl v19.16b, {v2.16b, v3.16b}, v19.16b
  ushl v26.8h, v26.8h, v20.8h
  uzp1 v26.16b, v21.16b, v26.16b
  sub v21.16b, v25.16b, v1.16b
  ldr q29, [x7, #176]
  tbl v23.16b, {v6.16b}, v29.16b
  ushl v2.8h, v31.8h, v20.8h
  cmhi v1.16b, v16.16b, v17.16b
  str q21, [x0, #416]
  and v24.16b, v26.16b, v0.16b
  umax v31.16b, v27.16b, v24.16b
  str q5, [x0, #304]
  ushl v29.8h, v23.8h, v20.8h
  ldr q23, [x7, #224]
  orr v22.16b, v22.16b, v1.16b
  ldr q16, [x7, #208]
  tbl v26.16b, {v3.16b, v4.16b}, v16.16b
  ushl v26.8h, v26.8h, v20.8h
  ldr q21, [x7, #192]
  tbl v5.16b, {v3.16b, v4.16b}, v21.16b
  uzp1 v1.16b, v2.16b, v29.16b
  ushl v21.8h, v5.8h, v20.8h
  sli v27.16b, v24.16b, #4
  ldr q2, [x7, #208]
  str q27, [x0, #64]
  sub v5.16b, v25.16b, v7.16b
  ushl v16.8h, v28.8h, v20.8h
  str q5, [x0, #432]
  ldr q29, [x7, #192]
  cmhi v28.16b, v31.16b, v17.16b
  tbl v5.16b, {v6.16b}, v29.16b
  str q30, [x0, #544]
  str q7, [x0, #176]
  ushl v7.8h, v19.8h, v20.8h
  uzp1 v21.16b, v21.16b, v26.16b
  sli v24.16b, v18.16b, #4
  str q27, [x0, #576]
  and v31.16b, v1.16b, v0.16b
  sub v1.16b, v25.16b, v27.16b
  tbl v2.16b, {v6.16b}, v2.16b
  sub v29.16b, v25.16b, v24.16b
  ldr q27, [x7, #240]
  ushl v30.8h, v2.8h, v20.8h
  and v21.16b, v21.16b, v0.16b
  ushl v18.8h, v5.8h, v20.8h
  uzp1 v26.16b, v18.16b, v30.16b
  str q1, [x0, #320]
  uzp1 v16.16b, v7.16b, v16.16b
  and v5.16b, v16.16b, v0.16b
  umax v1.16b, v5.16b, v31.16b
  cmhi v1.16b, v1.16b, v17.16b
  sub v2.16b, v17.16b, v5.16b
  sli v5.16b, v31.16b, #4
  and v16.16b, v26.16b, v0.16b
  umax v30.16b, v21.16b, v16.16b
  sub v7.16b, v17.16b, v21.16b
  ldr q19, [x7, #224]
  tbl v23.16b, {v6.16b}, v23.16b
  sli v21.16b, v16.16b, #4
  sli v31.16b, v2.16b, #4
  orr v28.16b, v22.16b, v28.16b
  sub v18.16b, v25.16b, v21.16b
  ushl v23.8h, v23.8h, v20.8h
  str q5, [x0, #592]
  str q18, [x0, #352]
  tbl v19.16b, {v3.16b, v4.16b}, v19.16b
  ldr q2, [x7, #240]
  tbl v18.16b, {v6.16b}, v2.16b
  tbl v22.16b, {v3.16b, v4.16b}, v27.16b
  ushl v19.8h, v19.8h, v20.8h
  ushl v4.8h, v18.8h, v20.8h
  ushl v6.8h, v22.8h, v20.8h
  uzp1 v23.16b, v23.16b, v4.16b
  uzp1 v6.16b, v19.16b, v6.16b
  and v23.16b, v23.16b, v0.16b
  str q5, [x0, #80]
  sub v26.16b, v25.16b, v31.16b
  orr v27.16b, v28.16b, v1.16b
  sub v22.16b, v25.16b, v5.16b
  str q26, [x0, #464]
  cmhi v20.16b, v30.16b, v17.16b
  and v28.16b, v6.16b, v0.16b
  sub v4.16b, v17.16b, v28.16b
  sli v16.16b, v7.16b, #4
  str q21, [x0, #96]
  orr v6.16b, v27.16b, v20.16b
  str q22, [x0, #336]
  umax v20.16b, v28.16b, v23.16b
  str q29, [x0, #448]
  sli v28.16b, v23.16b, #4
  str q28, [x0, #624]
  sub v19.16b, v25.16b, v28.16b
  str q19, [x0, #368]
  str q21, [x0, #608]
  sub v1.16b, v25.16b, v16.16b
  cmhi v0.16b, v20.16b, v17.16b
  orr v2.16b, v6.16b, v0.16b
  ext v26.16b, v2.16b, v2.16b, #8
  orr v7.16b, v2.16b, v26.16b
  cmtst v0.2d, v7.2d, v7.2d
  str q1, [x0, #480]
  sli v23.16b, v4.16b, #4
  str q23, [x0, #240]
  str q31, [x0, #208]
  str q16, [x0, #224]
  str q24, [x0, #192]
  sub v17.16b, v25.16b, v23.16b
  ushr v2.2d, v0.2d, #63
  str q17, [x0, #496]
  str q28, [x0, #112]
  umov x0, v2.d[0]
  ret
FASTP_END fastpq_dsa_windows2_neon

FASTP_TEXT fastpq_dsa_windows4_neon
/* The packed numbers are p = eta - s. Of the five parts of 128 bytes, the third and fourth are complements of the first two. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_windows4_neon
  ldp q31, q3, [x1]
  movi v25.16b, #15
  movi v1.16b, #8
  and v4.16b, v31.16b, v25.16b
  ldp q17, q19, [x1, #32]
  and v7.16b, v3.16b, v25.16b
  ushr v5.16b, v31.16b, #4
  ushr v16.16b, v3.16b, #4
  zip1 v27.16b, v4.16b, v5.16b
  movi v6.2d, #0
  and v23.16b, v17.16b, v25.16b
  ldp q30, q2, [x1, #64]
  and v18.16b, v30.16b, v25.16b
  ushr v20.16b, v30.16b, #4
  zip1 v28.16b, v18.16b, v20.16b
  ushr v24.16b, v17.16b, #4
  ushr v26.16b, v2.16b, #4
  ldp q21, q0, [x1, #96]
  and v29.16b, v19.16b, v25.16b
  and v3.16b, v21.16b, v25.16b
  umax v17.16b, v27.16b, v28.16b
  ushr v30.16b, v19.16b, #4
  cmhi v17.16b, v17.16b, v1.16b
  and v22.16b, v0.16b, v25.16b
  ushr v31.16b, v0.16b, #4
  and v25.16b, v2.16b, v25.16b
  zip2 v18.16b, v18.16b, v20.16b
  zip1 v2.16b, v7.16b, v16.16b
  ushr v21.16b, v21.16b, #4
  orr v6.16b, v6.16b, v17.16b
  zip2 v0.16b, v4.16b, v5.16b
  umax v5.16b, v0.16b, v18.16b
  cmhi v4.16b, v5.16b, v1.16b
  zip1 v5.16b, v25.16b, v26.16b
  sub v20.16b, v1.16b, v27.16b
  umax v19.16b, v2.16b, v5.16b
  cmhi v19.16b, v19.16b, v1.16b
  movi v17.16b, #136
  sli v27.16b, v28.16b, #4
  sli v28.16b, v20.16b, #4
  orr v6.16b, v6.16b, v4.16b
  orr v6.16b, v6.16b, v19.16b
  zip2 v19.16b, v7.16b, v16.16b
  str q27, [x0]
  sub v20.16b, v17.16b, v28.16b
  str q27, [x0, #512]
  sub v4.16b, v17.16b, v27.16b
  str q28, [x0, #128]
  zip1 v28.16b, v3.16b, v21.16b
  zip2 v27.16b, v25.16b, v26.16b
  umax v16.16b, v19.16b, v27.16b
  sub v26.16b, v1.16b, v0.16b
  sli v0.16b, v18.16b, #4
  sli v18.16b, v26.16b, #4
  sub v7.16b, v17.16b, v18.16b
  sub v25.16b, v17.16b, v0.16b
  str q18, [x0, #144]
  cmhi v16.16b, v16.16b, v1.16b
  orr v18.16b, v6.16b, v16.16b
  str q20, [x0, #384]
  str q7, [x0, #400]
  sub v16.16b, v1.16b, v2.16b
  str q4, [x0, #256]
  str q25, [x0, #272]
  str q0, [x0, #16]
  zip1 v20.16b, v23.16b, v24.16b
  sli v2.16b, v5.16b, #4
  str q2, [x0, #32]
  sli v5.16b, v16.16b, #4
  umax v25.16b, v20.16b, v28.16b
  sub v7.16b, v17.16b, v2.16b
  str q0, [x0, #528]
  str q5, [x0, #160]
  str q2, [x0, #544]
  str q7, [x0, #288]
  zip2 v4.16b, v23.16b, v24.16b
  sub v7.16b, v1.16b, v19.16b
  cmhi v0.16b, v25.16b, v1.16b
  sli v19.16b, v27.16b, #4
  sli v27.16b, v7.16b, #4
  orr v2.16b, v18.16b, v0.16b
  zip2 v26.16b, v3.16b, v21.16b
  str q19, [x0, #560]
  umax v6.16b, v4.16b, v26.16b
  sub v23.16b, v17.16b, v19.16b
  sub v25.16b, v1.16b, v20.16b
  cmhi v6.16b, v6.16b, v1.16b
  orr v6.16b, v2.16b, v6.16b
  sub v18.16b, v17.16b, v5.16b
  str q18, [x0, #416]
  zip1 v16.16b, v29.16b, v30.16b
  sli v20.16b, v28.16b, #4
  str q27, [x0, #176]
  sli v28.16b, v25.16b, #4
  sub v21.16b, v17.16b, v28.16b
  str q21, [x0, #448]
  zip1 v25.16b, v22.16b, v31.16b
  str q23, [x0, #304]
  sub v18.16b, v17.16b, v20.16b
  str q20, [x0, #64]
  str q19, [x0, #48]
  sub v21.16b, v1.16b, v4.16b
  sli v4.16b, v26.16b, #4
  umax v5.16b, v16.16b, v25.16b
  str q18, [x0, #320]
  sli v26.16b, v21.16b, #4
  sub v24.16b, v17.16b, v4.16b
  str q4, [x0, #80]
  cmhi v18.16b, v5.16b, v1.16b
  sub v7.16b, v17.16b, v27.16b
  str q7, [x0, #432]
  str q20, [x0, #576]
  sub v3.16b, v17.16b, v26.16b
  str q26, [x0, #208]
  str q3, [x0, #464]
  str q28, [x0, #192]
  zip2 v27.16b, v22.16b, v31.16b
  str q4, [x0, #592]
  sub v3.16b, v1.16b, v16.16b
  zip2 v5.16b, v29.16b, v30.16b
  sli v16.16b, v25.16b, #4
  umax v26.16b, v5.16b, v27.16b
  str q16, [x0, #608]
  cmhi v19.16b, v26.16b, v1.16b
  orr v23.16b, v6.16b, v18.16b
  orr v19.16b, v23.16b, v19.16b
  sli v25.16b, v3.16b, #4
  sub v28.16b, v17.16b, v25.16b
  str q25, [x0, #224]
  str q28, [x0, #480]
  sub v1.16b, v1.16b, v5.16b
  sli v5.16b, v27.16b, #4
  sli v27.16b, v1.16b, #4
  str q27, [x0, #240]
  sub v18.16b, v17.16b, v5.16b
  str q5, [x0, #112]
  str q24, [x0, #336]
  sub v31.16b, v17.16b, v27.16b
  str q31, [x0, #496]
  ext v2.16b, v19.16b, v19.16b, #8
  orr v25.16b, v19.16b, v2.16b
  sub v31.16b, v17.16b, v16.16b
  str q16, [x0, #96]
  str q31, [x0, #352]
  cmtst v16.2d, v25.2d, v25.2d
  ushr v31.2d, v16.2d, #63
  str q5, [x0, #624]
  str q18, [x0, #368]
  umov x0, v31.d[0]
  ret
FASTP_END fastpq_dsa_windows4_neon

FASTP_TEXT fastpq_dsa_prepare_t0_neon
/* -t0, t0, -t0 in 16-bit halfwords. The packed numbers are 4096 - t0. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_prepare_t0_neon
  movz w7, #4096
  FASTP_ADR x16, Ldsa_windows_fields13
  dup v7.8h, w7
  ldp q4, q5, [x16, #64]
  add x5, x0, #1024
  movz w13, #8191
  movz x6, #8
  dup v6.8h, w13
  ldp q0, q1, [x16]
  ldp q2, q3, [x16, #32]
  .p2align 4
Lfastpq_dsa_prepare_t0_neon_loop1:
  ldur q26, [x1]
  tbl v22.16b, {v26.16b}, v0.16b
  tbl v23.16b, {v26.16b}, v1.16b
  ldur q27, [x1, #13]
  ldur q29, [x1, #36]
  tbl v24.16b, {v29.16b}, v2.16b
  ushl v26.4s, v23.4s, v5.4s
  tbl v30.16b, {v29.16b}, v3.16b
  tbl v31.16b, {v27.16b}, v0.16b
  ushl v25.4s, v24.4s, v4.4s
  tbl v17.16b, {v27.16b}, v1.16b
  ldur q16, [x1, #26]
  ushl v17.4s, v17.4s, v5.4s
  add x1, x1, #52
  tbl v28.16b, {v16.16b}, v1.16b
  ushl v29.4s, v22.4s, v4.4s
  ushl v31.4s, v31.4s, v4.4s
  tbl v20.16b, {v16.16b}, v0.16b
  uzp1 v18.8h, v29.8h, v26.8h
  ushl v30.4s, v30.4s, v5.4s
  uzp1 v26.8h, v31.8h, v17.8h
  and v27.16b, v18.16b, v6.16b
  and v22.16b, v26.16b, v6.16b
  sub v26.8h, v22.8h, v7.8h
  ushl v31.4s, v20.4s, v4.4s
  ushl v28.4s, v28.4s, v5.4s
  uzp1 v18.8h, v31.8h, v28.8h
  uzp1 v23.8h, v25.8h, v30.8h
  and v16.16b, v23.16b, v6.16b
  sub v24.8h, v27.8h, v7.8h
  and v29.16b, v18.16b, v6.16b
  stp q24, q26, [x5]
  stp q24, q26, [x0]
  sub v17.8h, v29.8h, v7.8h
  sub v31.8h, v16.8h, v7.8h
  stp q17, q31, [x5, #32]
  add x5, x5, #64
  stp q17, q31, [x0, #32]
  sub v21.8h, v7.8h, v29.8h
  sub v25.8h, v7.8h, v27.8h
  sub v19.8h, v7.8h, v16.8h
  sub v22.8h, v7.8h, v22.8h
  stp q21, q19, [x0, #544]
  stp q25, q22, [x0, #512]
  add x0, x0, #64
  subs x6, x6, #1
  b.ne Lfastpq_dsa_prepare_t0_neon_loop1
  ret
FASTP_END fastpq_dsa_prepare_t0_neon

FASTP_TEXT fastpq_dsa_aim44_neon
/* The addresses x2 + 1 times the offsets, eight at a time. For public data. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_aim44_neon
  dup v0.2d, x2
  movz x3, #5
  .p2align 4
Lfastpq_dsa_aim44_neon_loop1:
  ldr q1, [x1], #16
  ushll v2.4s, v1.4h, #0
  ushll2 v3.4s, v1.8h, #0
  uaddw v4.2d, v0.2d, v2.2s
  uaddw2 v5.2d, v0.2d, v2.4s
  stp q4, q5, [x0], #32
  uaddw v6.2d, v0.2d, v3.2s
  uaddw2 v7.2d, v0.2d, v3.4s
  stp q6, q7, [x0], #32
  subs x3, x3, #1
  b.ne Lfastpq_dsa_aim44_neon_loop1
  ret
FASTP_END fastpq_dsa_aim44_neon

FASTP_TEXT fastpq_dsa_hint_c44_neon
/* The addresses x2 + 2 times the offsets, eight at a time. For public data. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_hint_c44_neon
  dup v0.2d, x2
  movz x3, #5
  .p2align 4
Lfastpq_dsa_hint_c44_neon_loop1:
  ldr q1, [x1], #16
  ushll v2.4s, v1.4h, #1
  ushll2 v3.4s, v1.8h, #1
  uaddw v4.2d, v0.2d, v2.2s
  uaddw2 v5.2d, v0.2d, v2.4s
  stp q4, q5, [x0], #32
  uaddw v6.2d, v0.2d, v3.2s
  uaddw2 v7.2d, v0.2d, v3.4s
  stp q6, q7, [x0], #32
  subs x3, x3, #1
  b.ne Lfastpq_dsa_hint_c44_neon_loop1
  ret
FASTP_END fastpq_dsa_hint_c44_neon

FASTP_TEXT fastpq_dsa_small_product44_neon
/* c s + beta + 1 in halfwords to x6, from the addresses at x7 and the offset x8. An iteration makes 64 entries and those
 * 128 further on. The bytes are summed modulo 256 and their upper nibbles separately. For eta = 2 three terms fit in a nibble before
 * that; for eta = 4 a byte holds 25 terms, so there are two sums. */
  .p2align 6
FASTP_STATIC fastpq_dsa_small_product44_neon
  movz x9, #2
  .p2align 4
Lfastpq_dsa_small_product44_neon_loop1:
  movi v7.16b, #1
  movi v0.16b, #17
  movi v2.16b, #17
  movi v6.16b, #1
  movi v5.16b, #1
  mov x10, x7
  movi v1.16b, #17
  movz x11, #13
  movi v4.16b, #1
  movi v3.16b, #17
  .p2align 4
Lfastpq_dsa_small_product44_neon_loop2:
  ldp x17, x15, [x10], #16
  add x16, x15, x8
  add x17, x17, x8
  ldr x15, [x10], #8
  ldp q17, q25, [x16]
  ldp q21, q31, [x17]
  add x13, x15, x8
  ldp q22, q27, [x13]
  ldp q24, q30, [x17, #32]
  ldp q20, q29, [x16, #32]
  add v29.16b, v30.16b, v29.16b
  add v23.16b, v24.16b, v20.16b
  add v19.16b, v31.16b, v25.16b
  add v19.16b, v19.16b, v27.16b
  add v1.16b, v1.16b, v19.16b
  ldp q28, q24, [x13, #32]
  add v21.16b, v21.16b, v17.16b
  add v16.16b, v29.16b, v24.16b
  add v24.16b, v23.16b, v28.16b
  add v20.16b, v21.16b, v22.16b
  usra v6.16b, v24.16b, #4
  usra v4.16b, v20.16b, #4
  add v2.16b, v2.16b, v24.16b
  usra v7.16b, v16.16b, #4
  add v3.16b, v3.16b, v16.16b
  usra v5.16b, v19.16b, #4
  add v0.16b, v0.16b, v20.16b
  subs x11, x11, #1
  b.ne Lfastpq_dsa_small_product44_neon_loop2
  uxtl2 v26.8h, v7.16b
  uxtl2 v23.8h, v5.16b
  shl v22.16b, v6.16b, #4
  sub v31.16b, v2.16b, v22.16b
  uxtl v28.8h, v5.8b
  shl v21.16b, v7.16b, #4
  uxtl v29.8h, v4.8b
  sub v19.16b, v3.16b, v21.16b
  shl v22.16b, v5.16b, #4
  add x8, x8, #64
  uxtl v30.8h, v6.8b
  sub v2.16b, v1.16b, v22.16b
  shl v5.16b, v4.16b, #4
  sub v18.16b, v0.16b, v5.16b
  uxtl2 v20.8h, v4.16b
  stp q29, q20, [x6, #256]
  uxtl v4.8h, v19.8b
  uxtl2 v27.8h, v31.16b
  uxtl v16.8h, v2.8b
  uxtl2 v25.8h, v2.16b
  stp q16, q25, [x6, #32]
  uxtl v25.8h, v31.8b
  uxtl2 v29.8h, v19.16b
  stp q28, q23, [x6, #288]
  uxtl v2.8h, v7.8b
  uxtl v17.8h, v18.8b
  stp q2, q26, [x6, #352]
  uxtl2 v7.8h, v18.16b
  stp q4, q29, [x6, #96]
  uxtl2 v16.8h, v6.16b
  stp q25, q27, [x6, #64]
  stp q17, q7, [x6]
  stp q30, q16, [x6, #320]
  add x6, x6, #128
  subs x9, x9, #1
  b.ne Lfastpq_dsa_small_product44_neon_loop1
  ret
FASTP_END fastpq_dsa_small_product44_neon

FASTP_TEXT fastpq_dsa_r0_44_neon
/* low becomes low - c s2 - beta - 1, which has to lie in [0, 2 (gamma2 - beta) - 2]. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_r0_44_neon
  sub sp, sp, #80
  .cfi_def_cfa 31, 80
  stp x29, x30, [sp, #0]
  stp d8, d9, [sp, #16]
  stp d10, d11, [sp, #32]
  stp d12, d13, [sp, #48]
  stp d14, d15, [sp, #64]
  .cfi_offset 29, -80
  .cfi_offset 30, -72
  .cfi_offset 72, -64
  .cfi_offset 73, -56
  .cfi_offset 74, -48
  .cfi_offset 75, -40
  .cfi_offset 76, -32
  .cfi_offset 77, -24
  .cfi_offset 78, -16
  .cfi_offset 79, -8
  mov x6, x3
  mov x7, x1
  mov x8, x2
  bl fastpq_dsa_small_product44_neon
  movz w4, #59234
  movi v0.2d, #0
  movz x5, #16
  movk w4, #2, lsl #16
  dup v1.4s, w4
  .p2align 4
Lfastpq_dsa_r0_44_neon_loop3:
  ldp q30, q25, [x3]
  ldp q23, q27, [x0, #32]
  usubw v13.4s, v23.4s, v25.4h
  ldp q29, q6, [x0]
  usubw2 v18.4s, v27.4s, v25.8h
  usubw2 v31.4s, v6.4s, v30.8h
  usubw v5.4s, v29.4s, v30.4h
  add x3, x3, #32
  stp q5, q31, [x0]
  stp q13, q18, [x0, #32]
  add x0, x0, #64
  cmhi v21.4s, v5.4s, v1.4s
  cmhi v7.4s, v31.4s, v1.4s
  cmhi v19.4s, v13.4s, v1.4s
  cmhi v28.4s, v18.4s, v1.4s
  orr v16.16b, v19.16b, v28.16b
  orr v7.16b, v21.16b, v7.16b
  orr v6.16b, v0.16b, v7.16b
  orr v0.16b, v6.16b, v16.16b
  subs x5, x5, #1
  b.ne Lfastpq_dsa_r0_44_neon_loop3
  ext v31.16b, v0.16b, v0.16b, #8
  orr v16.16b, v0.16b, v31.16b
  cmtst v17.2d, v16.2d, v16.2d
  ushr v21.2d, v17.2d, #63
  umov x0, v21.d[0]
  ldp x29, x30, [sp, #0]
  ldp d8, d9, [sp, #16]
  ldp d10, d11, [sp, #32]
  ldp d12, d13, [sp, #48]
  ldp d14, d15, [sp, #64]
  add sp, sp, #80
  .cfi_def_cfa 31, 0
  .cfi_restore 29
  .cfi_restore 30
  .cfi_restore 72
  .cfi_restore 73
  .cfi_restore 74
  .cfi_restore 75
  .cfi_restore 76
  .cfi_restore 77
  .cfi_restore 78
  .cfi_restore 79
  ret
FASTP_END fastpq_dsa_r0_44_neon

FASTP_TEXT fastpq_dsa_z_44_neon
/* With v the packed number, v - c s1 - beta - 1 has to lie in [0, 2 gamma1 - 2 beta - 2]. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_z_44_neon
  sub sp, sp, #80
  .cfi_def_cfa 31, 80
  stp x29, x30, [sp, #0]
  stp d8, d9, [sp, #16]
  stp d10, d11, [sp, #32]
  stp d12, d13, [sp, #48]
  stp d14, d15, [sp, #64]
  .cfi_offset 29, -80
  .cfi_offset 30, -72
  .cfi_offset 72, -64
  .cfi_offset 73, -56
  .cfi_offset 74, -48
  .cfi_offset 75, -40
  .cfi_offset 76, -32
  .cfi_offset 77, -24
  .cfi_offset 78, -16
  .cfi_offset 79, -8
  mov x6, x4
  mov x7, x2
  mov x8, x3
  bl fastpq_dsa_small_product44_neon
  FASTP_ADR x13, Ldsa_windows_fields18
  FASTP_ADR x5, Ldsa_windows_down18
  ldp q2, q19, [x13]
  movz x9, #8
  movz w2, #65378
  FASTP_ADR x8, Ldsa_windows_squeeze36
  ldr q3, [x13, #32]
  movk w2, #3, lsl #16
  movi v0.2d, #0
  movz w15, #79
  dup v4.4s, w15
  ldr q7, [x5]
  FASTP_ADR x12, Ldsa_windows_up18
  ldr q6, [x12]
  dup v5.4s, w2
  .p2align 4
Lfastpq_dsa_z_44_neon_loop3:
  ldr q22, [x1]
  ldur q21, [x1, #9]
  tbl v23.16b, {v22.16b}, v2.16b
  ldur q31, [x1, #36]
  ldur q17, [x1, #18]
  ldur q30, [x1, #45]
  ldur q24, [x1, #27]
  ushl v10.4s, v23.4s, v3.4s
  ldp q13, q20, [x4]
  tbl v1.16b, {v21.16b}, v2.16b
  ushl v1.4s, v1.4s, v3.4s
  tbl v25.16b, {v17.16b}, v2.16b
  tbl v29.16b, {v31.16b}, v2.16b
  ushr v19.4s, v1.4s, #14
  ushl v22.4s, v25.4s, v3.4s
  ldp q11, q9, [x4, #32]
  ldur q1, [x1, #54]
  tbl v26.16b, {v24.16b}, v2.16b
  ldur q12, [x1, #63]
  ushr v15.4s, v22.4s, #14
  usubw2 v18.4s, v19.4s, v13.8h
  ushr v19.4s, v10.4s, #14
  cmhi v14.4s, v18.4s, v5.4s
  usubw v23.4s, v19.4s, v13.4h
  cmhi v8.4s, v23.4s, v5.4s
  ushl v28.4s, v29.4s, v3.4s
  add v22.4s, v23.4s, v4.4s
  ushl v13.4s, v22.4s, v6.4s
  orr v8.16b, v0.16b, v8.16b
  ushr v0.4s, v28.4s, #14
  add v29.4s, v18.4s, v4.4s
  ushl v27.4s, v29.4s, v6.4s
  usubw v24.4s, v15.4s, v20.4h
  add v19.4s, v24.4s, v4.4s
  ushl v17.4s, v19.4s, v6.4s
  ushl v18.2d, v17.2d, v7.2d
  tbl v31.16b, {v12.16b}, v2.16b
  tbl v10.16b, {v30.16b}, v2.16b
  ushl v16.2d, v13.2d, v7.2d
  ushl v19.4s, v26.4s, v3.4s
  ushr v15.4s, v19.4s, #14
  usubw2 v23.4s, v15.4s, v20.8h
  tbl v28.16b, {v1.16b}, v2.16b
  ushl v20.4s, v28.4s, v3.4s
  ldr q12, [x8, #96]
  orr v14.16b, v8.16b, v14.16b
  usubw v15.4s, v0.4s, v11.4h
  add x4, x4, #64
  ldr q29, [x8, #112]
  ushl v17.2d, v27.2d, v7.2d
  add v13.4s, v15.4s, v4.4s
  add v30.4s, v23.4s, v4.4s
  ushl v31.4s, v31.4s, v3.4s
  ushl v21.4s, v10.4s, v3.4s
  cmhi v0.4s, v24.4s, v5.4s
  ldr q22, [x8, #80]
  ushr v25.4s, v21.4s, #14
  orr v24.16b, v14.16b, v0.16b
  tbl v10.16b, {v16.16b, v17.16b}, v22.16b
  ushr v28.4s, v31.4s, #14
  usubw2 v1.4s, v28.4s, v9.8h
  ushl v0.4s, v30.4s, v6.4s
  ldr q8, [x8, #32]
  usubw2 v28.4s, v25.4s, v11.8h
  add v21.4s, v28.4s, v4.4s
  ldr q25, [x8]
  tbl v30.16b, {v16.16b, v17.16b}, v25.16b
  cmhi v27.4s, v23.4s, v5.4s
  ushr v16.4s, v20.4s, #14
  ushl v19.2d, v0.2d, v7.2d
  ldr q25, [x8, #16]
  add v22.4s, v1.4s, v4.4s
  add x1, x1, #72
  usubw v11.4s, v16.4s, v9.4h
  tbl v9.16b, {v17.16b, v18.16b, v19.16b}, v25.16b
  ushl v23.4s, v22.4s, v6.4s
  add v16.4s, v11.4s, v4.4s
  cmhi v26.4s, v1.4s, v5.4s
  cmhi v15.4s, v15.4s, v5.4s
  orr v30.16b, v30.16b, v10.16b
  ushl v13.4s, v13.4s, v6.4s
  ldr q10, [x8, #128]
  ushl v23.2d, v23.2d, v7.2d
  ushl v20.2d, v13.2d, v7.2d
  ldr q14, [x8, #144]
  ushl v1.4s, v21.4s, v6.4s
  orr v27.16b, v24.16b, v27.16b
  ldr q24, [x8, #64]
  ushl v21.2d, v1.2d, v7.2d
  str q30, [x0], #16
  tbl v25.16b, {v17.16b, v18.16b, v19.16b}, v12.16b
  ushl v0.4s, v16.4s, v6.4s
  ushl v22.2d, v0.2d, v7.2d
  tbl v30.16b, {v19.16b, v20.16b, v21.16b}, v8.16b
  tbl v14.16b, {v23.16b}, v14.16b
  orr v13.16b, v9.16b, v25.16b
  ldr q18, [x8, #48]
  cmhi v9.4s, v28.4s, v5.4s
  tbl v12.16b, {v21.16b, v22.16b, v23.16b}, v18.16b
  tbl v8.16b, {v21.16b, v22.16b, v23.16b}, v10.16b
  orr v18.16b, v12.16b, v8.16b
  orr v31.16b, v27.16b, v15.16b
  tbl v15.16b, {v19.16b, v20.16b, v21.16b}, v29.16b
  orr v31.16b, v31.16b, v9.16b
  orr v16.16b, v30.16b, v15.16b
  tbl v12.16b, {v23.16b}, v24.16b
  str q13, [x0], #16
  str q16, [x0], #16
  orr v21.16b, v12.16b, v14.16b
  str q18, [x0], #16
  cmhi v17.4s, v11.4s, v5.4s
  orr v29.16b, v31.16b, v17.16b
  orr v0.16b, v29.16b, v26.16b
  str d21, [x0], #8
  subs x9, x9, #1
  b.ne Lfastpq_dsa_z_44_neon_loop3
  ext v31.16b, v0.16b, v0.16b, #8
  orr v16.16b, v0.16b, v31.16b
  cmtst v17.2d, v16.2d, v16.2d
  ushr v21.2d, v17.2d, #63
  umov x0, v21.d[0]
  ldp x29, x30, [sp, #0]
  ldp d8, d9, [sp, #16]
  ldp d10, d11, [sp, #32]
  ldp d12, d13, [sp, #48]
  ldp d14, d15, [sp, #64]
  add sp, sp, #80
  .cfi_def_cfa 31, 0
  .cfi_restore 29
  .cfi_restore 30
  .cfi_restore 72
  .cfi_restore 73
  .cfi_restore 74
  .cfi_restore 75
  .cfi_restore 76
  .cfi_restore 77
  .cfi_restore 78
  .cfi_restore 79
  ret
FASTP_END fastpq_dsa_z_44_neon

FASTP_TEXT fastpq_dsa_hint44_neon
/* e = gamma2 - x is summed in 32-bit words, from sums of seven terms in halfwords. The hint is 1 if e, unsigned, exceeds
 * 2 gamma2, less 1 where w1 is not 0. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_hint44_neon
  sub sp, sp, #16
  .cfi_def_cfa 31, 16
  stp d8, d9, [sp, #0]
  .cfi_offset 72, -16
  .cfi_offset 73, -8
  movz w6, #59313
  movk w6, #2, lsl #16
  FASTP_ADR x7, Ldsa_windows_nonzero6
  movi v0.2d, #0
  dup v8.4s, w6
  movz x9, #8
  movi v2.2d, #0
  .p2align 4
Lfastpq_dsa_hint44_neon_loop1:
  ldp q20, q19, [x1, #32]
  mov x8, x4
  ldp q3, q24, [x1]
  ldp q30, q31, [x1, #64]
  ldp q16, q29, [x1, #96]
  movz x15, #5
  sub v21.4s, v8.4s, v30.4s
  sub v25.4s, v8.4s, v16.4s
  sub v17.4s, v8.4s, v20.4s
  sub v18.4s, v8.4s, v19.4s
  sub v26.4s, v8.4s, v29.4s
  sub v6.4s, v8.4s, v24.4s
  sub v5.4s, v8.4s, v3.4s
  sub v22.4s, v8.4s, v31.4s
  .p2align 4
Lfastpq_dsa_hint44_neon_loop2:
  ldp x12, x10, [x8], #16
  add x14, x12, x3
  add x10, x10, x3
  ldp x16, x11, [x8], #16
  ldp x17, x13, [x8], #16
  add x13, x13, x3
  ldr x12, [x8], #8
  add x17, x17, x3
  add x5, x12, x3
  ldp q30, q4, [x10]
  ldp q27, q3, [x10, #32]
  ldp q31, q24, [x14]
  ldp q23, q20, [x14, #32]
  add v3.8h, v20.8h, v3.8h
  add v1.8h, v31.8h, v30.8h
  add x10, x16, x3
  ldp q29, q28, [x10]
  ldp q16, q20, [x10, #32]
  add v23.8h, v23.8h, v27.8h
  add v4.8h, v24.8h, v4.8h
  add x11, x11, x3
  add v1.8h, v1.8h, v29.8h
  add v30.8h, v3.8h, v20.8h
  ldp q7, q19, [x11]
  ldp q29, q31, [x11, #32]
  add v24.8h, v4.8h, v28.8h
  add v28.8h, v23.8h, v16.8h
  add v16.8h, v28.8h, v29.8h
  ldp q27, q28, [x17, #32]
  add v1.8h, v1.8h, v7.8h
  add v29.8h, v24.8h, v19.8h
  add v20.8h, v16.8h, v27.8h
  ldp q23, q27, [x17]
  add v24.8h, v29.8h, v27.8h
  ldp q4, q3, [x13]
  add v16.8h, v1.8h, v23.8h
  ldp q7, q19, [x5]
  add v30.8h, v30.8h, v31.8h
  add v24.8h, v24.8h, v3.8h
  add v23.8h, v16.8h, v4.8h
  add v27.8h, v23.8h, v7.8h
  ssubw2 v6.4s, v6.4s, v27.8h
  ldp q1, q31, [x13, #32]
  ldp q3, q16, [x5, #32]
  add v24.8h, v24.8h, v19.8h
  add v20.8h, v20.8h, v1.8h
  ssubw2 v18.4s, v18.4s, v24.8h
  add v28.8h, v30.8h, v28.8h
  add v30.8h, v28.8h, v31.8h
  ssubw v5.4s, v5.4s, v27.4h
  add v7.8h, v30.8h, v16.8h
  ssubw2 v26.4s, v26.4s, v7.8h
  ssubw v25.4s, v25.4s, v7.4h
  add v7.8h, v20.8h, v3.8h
  ssubw v17.4s, v17.4s, v24.4h
  ssubw v21.4s, v21.4s, v7.4h
  ssubw2 v22.4s, v22.4s, v7.8h
  subs x15, x15, #1
  b.ne Lfastpq_dsa_hint44_neon_loop2
  ldp x17, x10, [x8], #16
  add x12, x17, x3
  add x5, x10, x3
  ldp x15, x14, [x8], #16
  movz w13, #59392
  ldp q29, q23, [x1, #64]
  add x16, x15, x3
  ldp q31, q30, [x1]
  add x14, x14, x3
  ldp q9, q27, [x12]
  ldp q1, q24, [x5]
  add v9.8h, v9.8h, v1.8h
  add v27.8h, v27.8h, v24.8h
  ldp q20, q28, [x16]
  add v28.8h, v27.8h, v28.8h
  ldp q4, q7, [x14]
  movz w17, #29696
  sub v30.4s, v8.4s, v30.4s
  add v24.8h, v9.8h, v20.8h
  add v4.8h, v24.8h, v4.8h
  ldp q24, q19, [x1, #32]
  ssubw2 v6.4s, v6.4s, v4.8h
  ldp q9, q3, [x5, #32]
  add v27.8h, v28.8h, v7.8h
  ldp q20, q1, [x12, #32]
  add v20.8h, v20.8h, v9.8h
  add v1.8h, v1.8h, v3.8h
  ldp q7, q28, [x16, #32]
  sub v3.4s, v8.4s, v19.4s
  sub v19.4s, v8.4s, v24.4s
  sub v16.4s, v8.4s, v29.4s
  sub v23.4s, v8.4s, v23.4s
  movk w13, #2, lsl #16
  sub v30.4s, v30.4s, v6.4s
  ssubw v5.4s, v5.4s, v4.4h
  ldp q4, q29, [x14, #32]
  add v9.8h, v1.8h, v28.8h
  ssubw2 v18.4s, v18.4s, v27.8h
  ssubw v17.4s, v17.4s, v27.4h
  add v20.8h, v20.8h, v7.8h
  ldr d28, [x2, #16]
  sub v24.4s, v3.4s, v18.4s
  add v7.8h, v9.8h, v29.8h
  abs v24.4s, v24.4s
  sub v1.4s, v8.4s, v31.4s
  add v31.8h, v20.8h, v4.8h
  ssubw v21.4s, v21.4s, v31.4h
  sub v19.4s, v19.4s, v17.4s
  add x3, x3, #64
  ldr q27, [x2]
  sub v3.4s, v1.4s, v5.4s
  ssubw v25.4s, v25.4s, v7.4h
  movk w17, #1, lsl #16
  ldp q29, q4, [x7]
  dup v20.4s, w17
  abs v9.4s, v3.4s
  cmge v9.4s, v9.4s, v20.4s
  ssubw2 v22.4s, v22.4s, v31.8h
  ldp q1, q31, [x1, #96]
  ssubw2 v26.4s, v26.4s, v7.8h
  sub v7.4s, v16.4s, v21.4s
  sub v16.4s, v23.4s, v22.4s
  tbl v3.16b, {v27.16b, v28.16b}, v4.16b
  abs v4.4s, v7.4s
  orr v7.16b, v2.16b, v9.16b
  sub v1.4s, v8.4s, v1.4s
  abs v2.4s, v19.4s
  abs v23.4s, v30.4s
  tbl v19.16b, {v27.16b, v28.16b}, v29.16b
  cmge v30.4s, v2.4s, v20.4s
  cmge v29.4s, v23.4s, v20.4s
  orr v2.16b, v7.16b, v29.16b
  ldp q7, q23, [x7, #64]
  sub v9.4s, v1.4s, v25.4s
  sub v31.4s, v8.4s, v31.4s
  dup v1.4s, w13
  cmge v29.4s, v4.4s, v20.4s
  cmtst v4.8h, v19.8h, v7.8h
  saddw2 v19.4s, v1.4s, v4.8h
  cmhi v6.4s, v6.4s, v19.4s
  saddw v4.4s, v1.4s, v4.4h
  add x2, x2, #24
  abs v9.4s, v9.4s
  orr v2.16b, v2.16b, v30.16b
  cmtst v30.8h, v3.8h, v7.8h
  cmhi v5.4s, v5.4s, v4.4s
  ldp q3, q4, [x7, #32]
  tbl v19.16b, {v27.16b, v28.16b}, v3.16b
  saddw2 v3.4s, v1.4s, v30.8h
  cmhi v3.4s, v18.4s, v3.4s
  tbl v28.16b, {v27.16b, v28.16b}, v4.16b
  sub v31.4s, v31.4s, v26.4s
  saddw v4.4s, v1.4s, v30.4h
  cmtst v19.8h, v19.8h, v7.8h
  abs v31.4s, v31.4s
  saddw2 v27.4s, v1.4s, v19.8h
  cmtst v30.8h, v28.8h, v7.8h
  cmhi v27.4s, v22.4s, v27.4s
  abs v16.4s, v16.4s
  cmge v9.4s, v9.4s, v20.4s
  cmge v16.4s, v16.4s, v20.4s
  cmhi v17.4s, v17.4s, v4.4s
  saddw v22.4s, v1.4s, v30.4h
  saddw2 v28.4s, v1.4s, v30.8h
  cmge v24.4s, v24.4s, v20.4s
  orr v18.16b, v2.16b, v24.16b
  orr v24.16b, v18.16b, v29.16b
  uzp1 v2.8h, v5.8h, v6.8h
  saddw v7.4s, v1.4s, v19.4h
  cmhi v30.4s, v21.4s, v7.4s
  uzp1 v5.8h, v17.8h, v3.8h
  cmhi v4.4s, v26.4s, v28.4s
  uzp1 v17.16b, v2.16b, v5.16b
  and v6.16b, v17.16b, v23.16b
  cmhi v2.4s, v25.4s, v22.4s
  uzp1 v26.8h, v30.8h, v27.8h
  uzp1 v21.8h, v2.8h, v4.8h
  uzp1 v29.16b, v26.16b, v21.16b
  and v26.16b, v29.16b, v23.16b
  addp v18.16b, v6.16b, v26.16b
  addp v23.16b, v18.16b, v18.16b
  addp v18.16b, v23.16b, v23.16b
  add x1, x1, #128
  str s18, [x0], #4
  orr v22.16b, v24.16b, v16.16b
  sub v3.16b, v0.16b, v17.16b
  orr v7.16b, v22.16b, v9.16b
  cmge v4.4s, v31.4s, v20.4s
  orr v2.16b, v7.16b, v4.16b
  sub v0.16b, v3.16b, v29.16b
  subs x9, x9, #1
  b.ne Lfastpq_dsa_hint44_neon_loop1
  ext v8.16b, v2.16b, v2.16b, #8
  orr v25.16b, v2.16b, v8.16b
  cmtst v4.2d, v25.2d, v25.2d
  uaddlv h27, v0.16b
  umov w0, v27.h[0]
  ushr v28.2d, v4.2d, #63
  umov x1, v28.d[0]
  orr x0, x0, x1, lsl #10
  ldp d8, d9, [sp, #0]
  add sp, sp, #16
  .cfi_def_cfa 31, 0
  .cfi_restore 72
  .cfi_restore 73
  ret
FASTP_END fastpq_dsa_hint44_neon

FASTP_TEXT fastpq_dsa_aim65_neon
/* The addresses x2 + 1 times the offsets, eight at a time. For public data. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_aim65_neon
  dup v0.2d, x2
  movz x3, #7
  .p2align 4
Lfastpq_dsa_aim65_neon_loop1:
  ldr q1, [x1], #16
  ushll v2.4s, v1.4h, #0
  ushll2 v3.4s, v1.8h, #0
  uaddw v4.2d, v0.2d, v2.2s
  uaddw2 v5.2d, v0.2d, v2.4s
  stp q4, q5, [x0], #32
  uaddw v6.2d, v0.2d, v3.2s
  uaddw2 v7.2d, v0.2d, v3.4s
  stp q6, q7, [x0], #32
  subs x3, x3, #1
  b.ne Lfastpq_dsa_aim65_neon_loop1
  ret
FASTP_END fastpq_dsa_aim65_neon

FASTP_TEXT fastpq_dsa_hint_c65_neon
/* The addresses x2 + 2 times the offsets, eight at a time. For public data. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_hint_c65_neon
  dup v0.2d, x2
  movz x3, #7
  .p2align 4
Lfastpq_dsa_hint_c65_neon_loop1:
  ldr q1, [x1], #16
  ushll v2.4s, v1.4h, #1
  ushll2 v3.4s, v1.8h, #1
  uaddw v4.2d, v0.2d, v2.2s
  uaddw2 v5.2d, v0.2d, v2.4s
  stp q4, q5, [x0], #32
  uaddw v6.2d, v0.2d, v3.2s
  uaddw2 v7.2d, v0.2d, v3.4s
  stp q6, q7, [x0], #32
  subs x3, x3, #1
  b.ne Lfastpq_dsa_hint_c65_neon_loop1
  ret
FASTP_END fastpq_dsa_hint_c65_neon

FASTP_TEXT fastpq_dsa_small_product65_neon
/* c s + beta + 1 in halfwords to x6, from the addresses at x7 and the offset x8. An iteration makes 64 entries and those
 * 128 further on. The bytes are summed modulo 256 and their upper nibbles separately. For eta = 2 three terms fit in a nibble before
 * that; for eta = 4 a byte holds 25 terms, so there are two sums. */
  .p2align 6
FASTP_STATIC fastpq_dsa_small_product65_neon
  movz x9, #2
  .p2align 4
Lfastpq_dsa_small_product65_neon_loop1:
  movi v7.16b, #17
  movi v4.16b, #1
  movi v21.16b, #0
  movi v16.16b, #0
  movi v25.16b, #17
  movi v31.16b, #17
  movi v17.16b, #0
  movi v23.16b, #0
  movi v6.16b, #1
  movi v20.16b, #0
  movi v0.16b, #17
  movi v19.16b, #0
  mov x10, x7
  ldr x13, [x10], #8
  add x16, x13, x8
  ldp q18, q27, [x16, #32]
  usra v6.16b, v18.16b, #4
  movz x11, #6
  movi v5.16b, #1
  ldp q26, q30, [x16]
  usra v5.16b, v30.16b, #4
  add v3.16b, v0.16b, v27.16b
  add v0.16b, v31.16b, v26.16b
  add v2.16b, v25.16b, v18.16b
  add v1.16b, v7.16b, v30.16b
  movi v18.16b, #0
  usra v4.16b, v26.16b, #4
  movi v7.16b, #1
  usra v7.16b, v27.16b, #4
  movi v22.16b, #0
  .p2align 4
Lfastpq_dsa_small_product65_neon_loop2:
  ldp x15, x16, [x10], #16
  add x14, x15, x8
  add x13, x16, x8
  ldp x17, x12, [x10], #16
  add x17, x17, x8
  ldp x15, x16, [x10], #16
  ldp q30, q24, [x14]
  add v1.16b, v1.16b, v24.16b
  ldp q27, q26, [x13]
  ldp q28, q29, [x13, #32]
  add x13, x12, x8
  usra v5.16b, v24.16b, #4
  ldp q24, q31, [x14, #32]
  usra v6.16b, v24.16b, #4
  add v2.16b, v2.16b, v24.16b
  usra v21.16b, v26.16b, #4
  ldp x12, x14, [x10], #16
  add v0.16b, v0.16b, v30.16b
  usra v22.16b, v28.16b, #4
  ldp q25, q24, [x17]
  usra v23.16b, v29.16b, #4
  usra v20.16b, v27.16b, #4
  add v19.16b, v19.16b, v29.16b
  add v1.16b, v1.16b, v24.16b
  usra v4.16b, v30.16b, #4
  usra v4.16b, v25.16b, #4
  add v29.16b, v3.16b, v31.16b
  add v17.16b, v17.16b, v26.16b
  ldp q26, q30, [x17, #32]
  usra v5.16b, v24.16b, #4
  ldp q24, q3, [x13]
  add v17.16b, v17.16b, v3.16b
  add x17, x15, x8
  add v16.16b, v16.16b, v27.16b
  add v18.16b, v18.16b, v28.16b
  ldp q28, q27, [x13, #32]
  add x12, x12, x8
  usra v23.16b, v27.16b, #4
  usra v7.16b, v31.16b, #4
  add x14, x14, x8
  add v31.16b, v29.16b, v30.16b
  add v0.16b, v0.16b, v25.16b
  usra v20.16b, v24.16b, #4
  usra v7.16b, v30.16b, #4
  ldp q30, q29, [x17]
  add v19.16b, v19.16b, v27.16b
  add v18.16b, v18.16b, v28.16b
  usra v21.16b, v3.16b, #4
  usra v4.16b, v30.16b, #4
  add v27.16b, v2.16b, v26.16b
  add v1.16b, v1.16b, v29.16b
  usra v5.16b, v29.16b, #4
  ldp q3, q25, [x17, #32]
  usra v22.16b, v28.16b, #4
  add v2.16b, v27.16b, v3.16b
  add v16.16b, v16.16b, v24.16b
  add x13, x16, x8
  ldp q27, q24, [x13]
  usra v6.16b, v26.16b, #4
  ldp q26, q29, [x13, #32]
  usra v20.16b, v27.16b, #4
  usra v6.16b, v3.16b, #4
  add v3.16b, v31.16b, v25.16b
  add v0.16b, v0.16b, v30.16b
  ldp q30, q31, [x12, #32]
  usra v21.16b, v24.16b, #4
  add v16.16b, v16.16b, v27.16b
  ldp q28, q27, [x12]
  usra v22.16b, v26.16b, #4
  usra v5.16b, v27.16b, #4
  add v19.16b, v19.16b, v29.16b
  add v1.16b, v1.16b, v27.16b
  usra v7.16b, v25.16b, #4
  usra v23.16b, v29.16b, #4
  ldp q29, q25, [x14]
  usra v20.16b, v29.16b, #4
  add v17.16b, v17.16b, v24.16b
  ldp q24, q27, [x14, #32]
  add v19.16b, v19.16b, v27.16b
  add v18.16b, v18.16b, v26.16b
  usra v23.16b, v27.16b, #4
  usra v21.16b, v25.16b, #4
  add v16.16b, v16.16b, v29.16b
  usra v4.16b, v28.16b, #4
  add v18.16b, v18.16b, v24.16b
  add v2.16b, v2.16b, v30.16b
  usra v7.16b, v31.16b, #4
  usra v6.16b, v30.16b, #4
  add v0.16b, v0.16b, v28.16b
  usra v22.16b, v24.16b, #4
  add v3.16b, v3.16b, v31.16b
  add v17.16b, v17.16b, v25.16b
  subs x11, x11, #1
  b.ne Lfastpq_dsa_small_product65_neon_loop2
  shl v25.16b, v21.16b, #4
  shl v29.16b, v23.16b, #4
  shl v31.16b, v5.16b, #4
  sub v29.16b, v19.16b, v29.16b
  shl v27.16b, v4.16b, #4
  uaddl2 v30.8h, v7.16b, v23.16b
  shl v26.16b, v20.16b, #4
  sub v19.16b, v0.16b, v27.16b
  sub v28.16b, v1.16b, v31.16b
  shl v1.16b, v7.16b, #4
  uaddl v31.8h, v7.8b, v23.8b
  uaddl2 v0.8h, v5.16b, v21.16b
  uaddl v23.8h, v6.8b, v22.8b
  uaddl2 v27.8h, v6.16b, v22.16b
  uaddl v7.8h, v4.8b, v20.8b
  sub v24.16b, v16.16b, v26.16b
  uaddl v26.8h, v19.8b, v24.8b
  uaddl2 v16.8h, v19.16b, v24.16b
  stp q26, q16, [x6]
  uaddl v16.8h, v5.8b, v21.8b
  sub v21.16b, v17.16b, v25.16b
  uaddl v19.8h, v28.8b, v21.8b
  sub v1.16b, v3.16b, v1.16b
  uaddl2 v3.8h, v1.16b, v29.16b
  uaddl v17.8h, v1.8b, v29.8b
  stp q17, q3, [x6, #96]
  uaddl2 v21.8h, v28.16b, v21.16b
  stp q16, q0, [x6, #288]
  shl v26.16b, v22.16b, #4
  stp q23, q27, [x6, #320]
  stp q19, q21, [x6, #32]
  sub v26.16b, v18.16b, v26.16b
  uaddl2 v29.8h, v4.16b, v20.16b
  add x8, x8, #64
  shl v22.16b, v6.16b, #4
  sub v21.16b, v2.16b, v22.16b
  uaddl2 v18.8h, v21.16b, v26.16b
  uaddl v3.8h, v21.8b, v26.8b
  stp q31, q30, [x6, #352]
  stp q7, q29, [x6, #256]
  stp q3, q18, [x6, #64]
  add x6, x6, #128
  subs x9, x9, #1
  b.ne Lfastpq_dsa_small_product65_neon_loop1
  ret
FASTP_END fastpq_dsa_small_product65_neon

FASTP_TEXT fastpq_dsa_r0_65_neon
/* low becomes low - c s2 - beta - 1, which has to lie in [0, 2 (gamma2 - beta) - 2]. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_r0_65_neon
  sub sp, sp, #80
  .cfi_def_cfa 31, 80
  stp x29, x30, [sp, #0]
  stp d8, d9, [sp, #16]
  stp d10, d11, [sp, #32]
  stp d12, d13, [sp, #48]
  stp d14, d15, [sp, #64]
  .cfi_offset 29, -80
  .cfi_offset 30, -72
  .cfi_offset 72, -64
  .cfi_offset 73, -56
  .cfi_offset 74, -48
  .cfi_offset 75, -40
  .cfi_offset 76, -32
  .cfi_offset 77, -24
  .cfi_offset 78, -16
  .cfi_offset 79, -8
  mov x6, x3
  mov x7, x1
  mov x8, x2
  bl fastpq_dsa_small_product65_neon
  movz w10, #64630
  movi v0.2d, #0
  movk w10, #7, lsl #16
  dup v1.4s, w10
  movz x5, #16
  .p2align 4
Lfastpq_dsa_r0_65_neon_loop3:
  ldp q30, q25, [x3]
  ldp q23, q27, [x0, #32]
  usubw v13.4s, v23.4s, v25.4h
  ldp q29, q6, [x0]
  usubw2 v18.4s, v27.4s, v25.8h
  usubw2 v31.4s, v6.4s, v30.8h
  usubw v5.4s, v29.4s, v30.4h
  add x3, x3, #32
  stp q5, q31, [x0]
  stp q13, q18, [x0, #32]
  add x0, x0, #64
  cmhi v21.4s, v5.4s, v1.4s
  cmhi v7.4s, v31.4s, v1.4s
  cmhi v19.4s, v13.4s, v1.4s
  cmhi v28.4s, v18.4s, v1.4s
  orr v16.16b, v19.16b, v28.16b
  orr v7.16b, v21.16b, v7.16b
  orr v6.16b, v0.16b, v7.16b
  orr v0.16b, v6.16b, v16.16b
  subs x5, x5, #1
  b.ne Lfastpq_dsa_r0_65_neon_loop3
  ext v31.16b, v0.16b, v0.16b, #8
  orr v16.16b, v0.16b, v31.16b
  cmtst v17.2d, v16.2d, v16.2d
  ushr v21.2d, v17.2d, #63
  umov x0, v21.d[0]
  ldp x29, x30, [sp, #0]
  ldp d8, d9, [sp, #16]
  ldp d10, d11, [sp, #32]
  ldp d12, d13, [sp, #48]
  ldp d14, d15, [sp, #64]
  add sp, sp, #80
  .cfi_def_cfa 31, 0
  .cfi_restore 29
  .cfi_restore 30
  .cfi_restore 72
  .cfi_restore 73
  .cfi_restore 74
  .cfi_restore 75
  .cfi_restore 76
  .cfi_restore 77
  .cfi_restore 78
  .cfi_restore 79
  ret
FASTP_END fastpq_dsa_r0_65_neon

FASTP_TEXT fastpq_dsa_z_65_neon
/* With v the packed number, v - c s1 - beta - 1 has to lie in [0, 2 gamma1 - 2 beta - 2]. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_z_65_neon
  sub sp, sp, #80
  .cfi_def_cfa 31, 80
  stp x29, x30, [sp, #0]
  stp d8, d9, [sp, #16]
  stp d10, d11, [sp, #32]
  stp d12, d13, [sp, #48]
  stp d14, d15, [sp, #64]
  .cfi_offset 29, -80
  .cfi_offset 30, -72
  .cfi_offset 72, -64
  .cfi_offset 73, -56
  .cfi_offset 74, -48
  .cfi_offset 75, -40
  .cfi_offset 76, -32
  .cfi_offset 77, -24
  .cfi_offset 78, -16
  .cfi_offset 79, -8
  mov x6, x4
  mov x7, x2
  mov x8, x3
  bl fastpq_dsa_small_product65_neon
  FASTP_ADR x13, Ldsa_windows_fields20
  FASTP_ADR x6, Ldsa_windows_down20
  ldr q3, [x13, #32]
  movz w3, #65142
  ldr q7, [x6]
  ldp q2, q15, [x13]
  movi v0.2d, #0
  movz w11, #197
  dup v4.4s, w11
  FASTP_ADR x16, Ldsa_windows_up20
  movz x9, #8
  movk w3, #15, lsl #16
  dup v5.4s, w3
  FASTP_ADR x8, Ldsa_windows_squeeze40
  ldr q6, [x16]
  .p2align 4
Lfastpq_dsa_z_65_neon_loop3:
  ldr q26, [x1]
  tbl v27.16b, {v26.16b}, v2.16b
  ldur q30, [x1, #20]
  tbl v26.16b, {v30.16b}, v2.16b
  ldur q17, [x1, #10]
  ldur q25, [x1, #30]
  ldur q29, [x1, #70]
  tbl v16.16b, {v17.16b}, v2.16b
  ushl v20.4s, v27.4s, v3.4s
  ushr v1.4s, v20.4s, #12
  ldp q19, q14, [x4]
  tbl v27.16b, {v25.16b}, v2.16b
  ldur q31, [x1, #50]
  usubw v18.4s, v1.4s, v19.4h
  ushl v11.4s, v27.4s, v3.4s
  ldur q23, [x1, #60]
  tbl v9.16b, {v31.16b}, v2.16b
  ushl v30.4s, v26.4s, v3.4s
  cmhi v25.4s, v18.4s, v5.4s
  ldr q13, [x8, #48]
  tbl v12.16b, {v23.16b}, v2.16b
  ushr v8.4s, v11.4s, #12
  ushl v17.4s, v16.4s, v3.4s
  ldur q27, [x1, #40]
  tbl v23.16b, {v27.16b}, v2.16b
  ushr v1.4s, v17.4s, #12
  ushl v20.4s, v12.4s, v3.4s
  orr v0.16b, v0.16b, v25.16b
  ldp q22, q10, [x4, #32]
  add x4, x4, #64
  usubw2 v31.4s, v1.4s, v19.8h
  cmhi v21.4s, v31.4s, v5.4s
  ushr v11.4s, v30.4s, #12
  usubw2 v28.4s, v8.4s, v14.8h
  ushl v16.4s, v9.4s, v3.4s
  usubw v24.4s, v11.4s, v14.4h
  add v17.4s, v31.4s, v4.4s
  add v11.4s, v24.4s, v4.4s
  add v30.4s, v18.4s, v4.4s
  ushl v31.4s, v23.4s, v3.4s
  ushl v1.4s, v11.4s, v6.4s
  tbl v8.16b, {v29.16b}, v2.16b
  ushl v26.4s, v8.4s, v3.4s
  cmhi v18.4s, v24.4s, v5.4s
  ushr v19.4s, v20.4s, #12
  orr v25.16b, v0.16b, v21.16b
  ushr v23.4s, v31.4s, #12
  ldr q12, [x8, #16]
  usubw v27.4s, v19.4s, v10.4h
  ushr v8.4s, v16.4s, #12
  add v19.4s, v28.4s, v4.4s
  usubw v14.4s, v23.4s, v22.4h
  cmhi v29.4s, v14.4s, v5.4s
  ldr q0, [x8]
  add v31.4s, v14.4s, v4.4s
  usubw2 v8.4s, v8.4s, v22.8h
  add v21.4s, v8.4s, v4.4s
  orr v25.16b, v25.16b, v18.16b
  add x1, x1, #80
  ushl v11.4s, v17.4s, v6.4s
  ushr v24.4s, v26.4s, #12
  ushl v18.2d, v1.2d, v7.2d
  ushl v17.2d, v11.2d, v7.2d
  ldr q1, [x8, #64]
  add v15.4s, v27.4s, v4.4s
  ushl v26.4s, v19.4s, v6.4s
  ushl v16.4s, v30.4s, v6.4s
  usubw2 v9.4s, v24.4s, v10.8h
  ushl v16.2d, v16.2d, v7.2d
  tbl v0.16b, {v16.16b, v17.16b}, v0.16b
  ushl v19.2d, v26.2d, v7.2d
  str q0, [x0], #16
  ushl v10.4s, v31.4s, v6.4s
  cmhi v22.4s, v28.4s, v5.4s
  orr v11.16b, v25.16b, v22.16b
  ldr q30, [x8, #32]
  ushl v25.4s, v21.4s, v6.4s
  ushl v20.2d, v10.2d, v7.2d
  add v16.4s, v9.4s, v4.4s
  ushl v24.4s, v15.4s, v6.4s
  ushl v21.2d, v25.2d, v7.2d
  tbl v15.16b, {v17.16b, v18.16b, v19.16b}, v12.16b
  str q15, [x0], #16
  ushl v22.2d, v24.2d, v7.2d
  cmhi v14.4s, v9.4s, v5.4s
  tbl v0.16b, {v20.16b, v21.16b, v22.16b}, v13.16b
  tbl v17.16b, {v19.16b, v20.16b}, v30.16b
  str q17, [x0], #16
  cmhi v24.4s, v8.4s, v5.4s
  ushl v23.4s, v16.4s, v6.4s
  orr v16.16b, v11.16b, v29.16b
  ushl v23.2d, v23.2d, v7.2d
  tbl v9.16b, {v22.16b, v23.16b}, v1.16b
  str q0, [x0], #16
  orr v12.16b, v16.16b, v24.16b
  str q9, [x0], #16
  cmhi v8.4s, v27.4s, v5.4s
  orr v11.16b, v12.16b, v8.16b
  orr v0.16b, v11.16b, v14.16b
  subs x9, x9, #1
  b.ne Lfastpq_dsa_z_65_neon_loop3
  ext v31.16b, v0.16b, v0.16b, #8
  orr v16.16b, v0.16b, v31.16b
  cmtst v17.2d, v16.2d, v16.2d
  ushr v21.2d, v17.2d, #63
  umov x0, v21.d[0]
  ldp x29, x30, [sp, #0]
  ldp d8, d9, [sp, #16]
  ldp d10, d11, [sp, #32]
  ldp d12, d13, [sp, #48]
  ldp d14, d15, [sp, #64]
  add sp, sp, #80
  .cfi_def_cfa 31, 0
  .cfi_restore 29
  .cfi_restore 30
  .cfi_restore 72
  .cfi_restore 73
  .cfi_restore 74
  .cfi_restore 75
  .cfi_restore 76
  .cfi_restore 77
  .cfi_restore 78
  .cfi_restore 79
  ret
FASTP_END fastpq_dsa_z_65_neon

FASTP_TEXT fastpq_dsa_hint65_neon
/* e = gamma2 - x is summed in 32-bit words, from sums of seven terms in halfwords. The hint is 1 if e, unsigned, exceeds
 * 2 gamma2, less 1 where w1 is not 0. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_hint65_neon
  movz w12, #64827
  movk w12, #7, lsl #16
  movi v0.2d, #0
  movz x7, #8
  dup v2.4s, w12
  FASTP_ADR x6, Ldsa_windows_nonzero4
  .p2align 4
Lfastpq_dsa_hint65_neon_loop1:
  ldp q23, q20, [x1, #96]
  ldp q28, q31, [x1]
  ldp q27, q3, [x1, #64]
  sub v22.4s, v2.4s, v3.4s
  ldp q4, q19, [x1, #32]
  sub v17.4s, v2.4s, v4.4s
  sub v26.4s, v2.4s, v20.4s
  mov x8, x4
  sub v6.4s, v2.4s, v31.4s
  sub v21.4s, v2.4s, v27.4s
  sub v5.4s, v2.4s, v28.4s
  sub v18.4s, v2.4s, v19.4s
  movz x9, #7
  sub v25.4s, v2.4s, v23.4s
  .p2align 4
Lfastpq_dsa_hint65_neon_loop2:
  ldp x12, x10, [x8], #16
  add x14, x12, x3
  add x10, x10, x3
  ldp x16, x11, [x8], #16
  ldp x17, x13, [x8], #16
  add x13, x13, x3
  ldr x12, [x8], #8
  add x17, x17, x3
  add x5, x12, x3
  ldp q30, q4, [x10]
  ldp q27, q3, [x10, #32]
  ldp q31, q24, [x14]
  ldp q23, q20, [x14, #32]
  add v3.8h, v20.8h, v3.8h
  add v1.8h, v31.8h, v30.8h
  add x10, x16, x3
  ldp q29, q28, [x10]
  ldp q16, q20, [x10, #32]
  add v23.8h, v23.8h, v27.8h
  add v4.8h, v24.8h, v4.8h
  add x11, x11, x3
  add v1.8h, v1.8h, v29.8h
  add v30.8h, v3.8h, v20.8h
  ldp q7, q19, [x11]
  ldp q29, q31, [x11, #32]
  add v24.8h, v4.8h, v28.8h
  add v28.8h, v23.8h, v16.8h
  add v16.8h, v28.8h, v29.8h
  ldp q27, q28, [x17, #32]
  add v1.8h, v1.8h, v7.8h
  add v29.8h, v24.8h, v19.8h
  add v20.8h, v16.8h, v27.8h
  ldp q23, q27, [x17]
  add v24.8h, v29.8h, v27.8h
  ldp q4, q3, [x13]
  add v16.8h, v1.8h, v23.8h
  ldp q7, q19, [x5]
  add v30.8h, v30.8h, v31.8h
  add v24.8h, v24.8h, v3.8h
  add v23.8h, v16.8h, v4.8h
  add v27.8h, v23.8h, v7.8h
  ssubw2 v6.4s, v6.4s, v27.8h
  ldp q1, q31, [x13, #32]
  ldp q3, q16, [x5, #32]
  add v24.8h, v24.8h, v19.8h
  add v20.8h, v20.8h, v1.8h
  ssubw2 v18.4s, v18.4s, v24.8h
  add v28.8h, v30.8h, v28.8h
  add v30.8h, v28.8h, v31.8h
  ssubw v5.4s, v5.4s, v27.4h
  add v7.8h, v30.8h, v16.8h
  ssubw2 v26.4s, v26.4s, v7.8h
  ssubw v25.4s, v25.4s, v7.4h
  add v7.8h, v20.8h, v3.8h
  ssubw v17.4s, v17.4s, v24.4h
  ssubw v21.4s, v21.4s, v7.4h
  ssubw2 v22.4s, v22.4s, v7.8h
  subs x9, x9, #1
  b.ne Lfastpq_dsa_hint65_neon_loop2
  ldr q24, [x2]
  ldp q1, q29, [x6]
  tbl v4.16b, {v24.16b}, v29.16b
  movz w14, #65024
  movk w14, #7, lsl #16
  dup v7.4s, w14
  ldp q3, q19, [x6, #32]
  ldp q29, q23, [x6, #64]
  tbl v27.16b, {v24.16b}, v19.16b
  tbl v20.16b, {v24.16b}, v3.16b
  cmtst v19.8h, v27.8h, v29.8h
  tbl v31.16b, {v24.16b}, v1.16b
  add x3, x3, #64
  cmtst v1.8h, v20.8h, v29.8h
  cmtst v31.8h, v31.8h, v29.8h
  saddw v24.4s, v7.4s, v31.4h
  saddw2 v27.4s, v7.4s, v31.8h
  add x2, x2, #16
  cmtst v16.8h, v4.8h, v29.8h
  saddw v30.4s, v7.4s, v19.4h
  cmhi v25.4s, v25.4s, v30.4s
  saddw2 v4.4s, v7.4s, v16.8h
  saddw v30.4s, v7.4s, v16.4h
  cmhi v6.4s, v6.4s, v27.4s
  cmhi v17.4s, v17.4s, v30.4s
  saddw v3.4s, v7.4s, v1.4h
  saddw2 v29.4s, v7.4s, v1.8h
  cmhi v27.4s, v21.4s, v3.4s
  cmhi v31.4s, v22.4s, v29.4s
  cmhi v28.4s, v18.4s, v4.4s
  saddw2 v3.4s, v7.4s, v19.8h
  add x1, x1, #128
  cmhi v30.4s, v5.4s, v24.4s
  cmhi v24.4s, v26.4s, v3.4s
  uzp1 v1.8h, v25.8h, v24.8h
  uzp1 v26.8h, v30.8h, v6.8h
  uzp1 v18.8h, v17.8h, v28.8h
  uzp1 v24.16b, v26.16b, v18.16b
  uzp1 v21.8h, v27.8h, v31.8h
  uzp1 v19.16b, v21.16b, v1.16b
  and v21.16b, v19.16b, v23.16b
  and v28.16b, v24.16b, v23.16b
  addp v30.16b, v28.16b, v21.16b
  addp v26.16b, v30.16b, v30.16b
  addp v25.16b, v26.16b, v26.16b
  str s25, [x0], #4
  sub v18.16b, v0.16b, v24.16b
  sub v0.16b, v18.16b, v19.16b
  subs x7, x7, #1
  b.ne Lfastpq_dsa_hint65_neon_loop1
  uaddlv h20, v0.16b
  umov w0, v20.h[0]
  ret
FASTP_END fastpq_dsa_hint65_neon

FASTP_TEXT fastpq_dsa_aim87_neon
/* The addresses x2 + 1 times the offsets, eight at a time. For public data. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_aim87_neon
  dup v0.2d, x2
  movz x3, #8
  .p2align 4
Lfastpq_dsa_aim87_neon_loop1:
  ldr q1, [x1], #16
  ushll v2.4s, v1.4h, #0
  ushll2 v3.4s, v1.8h, #0
  uaddw v4.2d, v0.2d, v2.2s
  uaddw2 v5.2d, v0.2d, v2.4s
  stp q4, q5, [x0], #32
  uaddw v6.2d, v0.2d, v3.2s
  uaddw2 v7.2d, v0.2d, v3.4s
  stp q6, q7, [x0], #32
  subs x3, x3, #1
  b.ne Lfastpq_dsa_aim87_neon_loop1
  ret
FASTP_END fastpq_dsa_aim87_neon

FASTP_TEXT fastpq_dsa_hint_c87_neon
/* The addresses x2 + 2 times the offsets, eight at a time. For public data. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_hint_c87_neon
  dup v0.2d, x2
  movz x3, #8
  .p2align 4
Lfastpq_dsa_hint_c87_neon_loop1:
  ldr q1, [x1], #16
  ushll v2.4s, v1.4h, #1
  ushll2 v3.4s, v1.8h, #1
  uaddw v4.2d, v0.2d, v2.2s
  uaddw2 v5.2d, v0.2d, v2.4s
  stp q4, q5, [x0], #32
  uaddw v6.2d, v0.2d, v3.2s
  uaddw2 v7.2d, v0.2d, v3.4s
  stp q6, q7, [x0], #32
  subs x3, x3, #1
  b.ne Lfastpq_dsa_hint_c87_neon_loop1
  ret
FASTP_END fastpq_dsa_hint_c87_neon

FASTP_TEXT fastpq_dsa_small_product87_neon
/* c s + beta + 1 in halfwords to x6, from the addresses at x7 and the offset x8. An iteration makes 64 entries and those
 * 128 further on. The bytes are summed modulo 256 and their upper nibbles separately. For eta = 2 three terms fit in a nibble before
 * that; for eta = 4 a byte holds 25 terms, so there are two sums. */
  .p2align 6
FASTP_STATIC fastpq_dsa_small_product87_neon
  movz x9, #2
  .p2align 4
Lfastpq_dsa_small_product87_neon_loop1:
  mov x10, x7
  movi v0.16b, #17
  movi v1.16b, #17
  movz x11, #20
  movi v2.16b, #17
  movi v3.16b, #17
  movi v4.16b, #1
  movi v5.16b, #1
  movi v6.16b, #1
  movi v7.16b, #1
  .p2align 4
Lfastpq_dsa_small_product87_neon_loop2:
  ldp x17, x15, [x10], #16
  add x16, x15, x8
  add x17, x17, x8
  ldr x15, [x10], #8
  ldp q17, q25, [x16]
  ldp q21, q31, [x17]
  add x13, x15, x8
  ldp q22, q27, [x13]
  ldp q24, q30, [x17, #32]
  ldp q20, q29, [x16, #32]
  add v29.16b, v30.16b, v29.16b
  add v23.16b, v24.16b, v20.16b
  add v19.16b, v31.16b, v25.16b
  add v19.16b, v19.16b, v27.16b
  add v1.16b, v1.16b, v19.16b
  ldp q28, q24, [x13, #32]
  add v21.16b, v21.16b, v17.16b
  add v16.16b, v29.16b, v24.16b
  add v24.16b, v23.16b, v28.16b
  add v20.16b, v21.16b, v22.16b
  usra v6.16b, v24.16b, #4
  usra v4.16b, v20.16b, #4
  add v2.16b, v2.16b, v24.16b
  usra v7.16b, v16.16b, #4
  add v3.16b, v3.16b, v16.16b
  usra v5.16b, v19.16b, #4
  add v0.16b, v0.16b, v20.16b
  subs x11, x11, #1
  b.ne Lfastpq_dsa_small_product87_neon_loop2
  uxtl2 v26.8h, v7.16b
  uxtl2 v23.8h, v5.16b
  shl v22.16b, v6.16b, #4
  sub v31.16b, v2.16b, v22.16b
  uxtl v28.8h, v5.8b
  shl v21.16b, v7.16b, #4
  uxtl v29.8h, v4.8b
  sub v19.16b, v3.16b, v21.16b
  shl v22.16b, v5.16b, #4
  add x8, x8, #64
  uxtl v30.8h, v6.8b
  sub v2.16b, v1.16b, v22.16b
  shl v5.16b, v4.16b, #4
  sub v18.16b, v0.16b, v5.16b
  uxtl2 v20.8h, v4.16b
  stp q29, q20, [x6, #256]
  uxtl v4.8h, v19.8b
  uxtl2 v27.8h, v31.16b
  uxtl v16.8h, v2.8b
  uxtl2 v25.8h, v2.16b
  stp q16, q25, [x6, #32]
  uxtl v25.8h, v31.8b
  uxtl2 v29.8h, v19.16b
  stp q28, q23, [x6, #288]
  uxtl v2.8h, v7.8b
  uxtl v17.8h, v18.8b
  stp q2, q26, [x6, #352]
  uxtl2 v7.8h, v18.16b
  stp q4, q29, [x6, #96]
  uxtl2 v16.8h, v6.16b
  stp q25, q27, [x6, #64]
  stp q17, q7, [x6]
  stp q30, q16, [x6, #320]
  add x6, x6, #128
  subs x9, x9, #1
  b.ne Lfastpq_dsa_small_product87_neon_loop1
  ret
FASTP_END fastpq_dsa_small_product87_neon

FASTP_TEXT fastpq_dsa_r0_87_neon
/* low becomes low - c s2 - beta - 1, which has to lie in [0, 2 (gamma2 - beta) - 2]. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_r0_87_neon
  sub sp, sp, #80
  .cfi_def_cfa 31, 80
  stp x29, x30, [sp, #0]
  stp d8, d9, [sp, #16]
  stp d10, d11, [sp, #32]
  stp d12, d13, [sp, #48]
  stp d14, d15, [sp, #64]
  .cfi_offset 29, -80
  .cfi_offset 30, -72
  .cfi_offset 72, -64
  .cfi_offset 73, -56
  .cfi_offset 74, -48
  .cfi_offset 75, -40
  .cfi_offset 76, -32
  .cfi_offset 77, -24
  .cfi_offset 78, -16
  .cfi_offset 79, -8
  mov x6, x3
  mov x7, x1
  mov x8, x2
  bl fastpq_dsa_small_product87_neon
  movz w4, #64782
  movi v0.2d, #0
  movz x5, #16
  movk w4, #7, lsl #16
  dup v1.4s, w4
  .p2align 4
Lfastpq_dsa_r0_87_neon_loop3:
  ldp q30, q25, [x3]
  ldp q23, q27, [x0, #32]
  usubw v13.4s, v23.4s, v25.4h
  ldp q29, q6, [x0]
  usubw2 v18.4s, v27.4s, v25.8h
  usubw2 v31.4s, v6.4s, v30.8h
  usubw v5.4s, v29.4s, v30.4h
  add x3, x3, #32
  stp q5, q31, [x0]
  stp q13, q18, [x0, #32]
  add x0, x0, #64
  cmhi v21.4s, v5.4s, v1.4s
  cmhi v7.4s, v31.4s, v1.4s
  cmhi v19.4s, v13.4s, v1.4s
  cmhi v28.4s, v18.4s, v1.4s
  orr v16.16b, v19.16b, v28.16b
  orr v7.16b, v21.16b, v7.16b
  orr v6.16b, v0.16b, v7.16b
  orr v0.16b, v6.16b, v16.16b
  subs x5, x5, #1
  b.ne Lfastpq_dsa_r0_87_neon_loop3
  ext v31.16b, v0.16b, v0.16b, #8
  orr v16.16b, v0.16b, v31.16b
  cmtst v17.2d, v16.2d, v16.2d
  ushr v21.2d, v17.2d, #63
  umov x0, v21.d[0]
  ldp x29, x30, [sp, #0]
  ldp d8, d9, [sp, #16]
  ldp d10, d11, [sp, #32]
  ldp d12, d13, [sp, #48]
  ldp d14, d15, [sp, #64]
  add sp, sp, #80
  .cfi_def_cfa 31, 0
  .cfi_restore 29
  .cfi_restore 30
  .cfi_restore 72
  .cfi_restore 73
  .cfi_restore 74
  .cfi_restore 75
  .cfi_restore 76
  .cfi_restore 77
  .cfi_restore 78
  .cfi_restore 79
  ret
FASTP_END fastpq_dsa_r0_87_neon

FASTP_TEXT fastpq_dsa_z_87_neon
/* With v the packed number, v - c s1 - beta - 1 has to lie in [0, 2 gamma1 - 2 beta - 2]. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_z_87_neon
  sub sp, sp, #80
  .cfi_def_cfa 31, 80
  stp x29, x30, [sp, #0]
  stp d8, d9, [sp, #16]
  stp d10, d11, [sp, #32]
  stp d12, d13, [sp, #48]
  stp d14, d15, [sp, #64]
  .cfi_offset 29, -80
  .cfi_offset 30, -72
  .cfi_offset 72, -64
  .cfi_offset 73, -56
  .cfi_offset 74, -48
  .cfi_offset 75, -40
  .cfi_offset 76, -32
  .cfi_offset 77, -24
  .cfi_offset 78, -16
  .cfi_offset 79, -8
  mov x6, x4
  mov x7, x2
  mov x8, x3
  bl fastpq_dsa_small_product87_neon
  movi v0.2d, #0
  FASTP_ADR x11, Ldsa_windows_up20
  FASTP_ADR x2, Ldsa_windows_down20
  FASTP_ADR x13, Ldsa_windows_fields20
  ldr q7, [x2]
  ldr q6, [x11]
  movz w12, #65294
  movk w12, #15, lsl #16
  movz x9, #8
  movz w17, #121
  ldr q3, [x13, #32]
  dup v5.4s, w12
  dup v4.4s, w17
  FASTP_ADR x8, Ldsa_windows_squeeze40
  ldp q2, q12, [x13]
  .p2align 4
Lfastpq_dsa_z_87_neon_loop3:
  ldr q26, [x1]
  tbl v27.16b, {v26.16b}, v2.16b
  ldur q30, [x1, #20]
  tbl v26.16b, {v30.16b}, v2.16b
  ldur q17, [x1, #10]
  ldur q25, [x1, #30]
  ldur q29, [x1, #70]
  tbl v16.16b, {v17.16b}, v2.16b
  ushl v20.4s, v27.4s, v3.4s
  ushr v1.4s, v20.4s, #12
  ldp q19, q14, [x4]
  tbl v27.16b, {v25.16b}, v2.16b
  ldur q31, [x1, #50]
  usubw v18.4s, v1.4s, v19.4h
  ushl v11.4s, v27.4s, v3.4s
  ldur q23, [x1, #60]
  tbl v9.16b, {v31.16b}, v2.16b
  ushl v30.4s, v26.4s, v3.4s
  cmhi v25.4s, v18.4s, v5.4s
  ldr q13, [x8, #48]
  tbl v12.16b, {v23.16b}, v2.16b
  ushr v8.4s, v11.4s, #12
  ushl v17.4s, v16.4s, v3.4s
  ldur q27, [x1, #40]
  tbl v23.16b, {v27.16b}, v2.16b
  ushr v1.4s, v17.4s, #12
  ushl v20.4s, v12.4s, v3.4s
  orr v0.16b, v0.16b, v25.16b
  ldp q22, q10, [x4, #32]
  add x4, x4, #64
  usubw2 v31.4s, v1.4s, v19.8h
  cmhi v21.4s, v31.4s, v5.4s
  ushr v11.4s, v30.4s, #12
  usubw2 v28.4s, v8.4s, v14.8h
  ushl v16.4s, v9.4s, v3.4s
  usubw v24.4s, v11.4s, v14.4h
  add v17.4s, v31.4s, v4.4s
  add v11.4s, v24.4s, v4.4s
  add v30.4s, v18.4s, v4.4s
  ushl v31.4s, v23.4s, v3.4s
  ushl v1.4s, v11.4s, v6.4s
  tbl v8.16b, {v29.16b}, v2.16b
  ushl v26.4s, v8.4s, v3.4s
  cmhi v18.4s, v24.4s, v5.4s
  ushr v19.4s, v20.4s, #12
  orr v25.16b, v0.16b, v21.16b
  ushr v23.4s, v31.4s, #12
  ldr q12, [x8, #16]
  usubw v27.4s, v19.4s, v10.4h
  ushr v8.4s, v16.4s, #12
  add v19.4s, v28.4s, v4.4s
  usubw v14.4s, v23.4s, v22.4h
  cmhi v29.4s, v14.4s, v5.4s
  ldr q0, [x8]
  add v31.4s, v14.4s, v4.4s
  usubw2 v8.4s, v8.4s, v22.8h
  add v21.4s, v8.4s, v4.4s
  orr v25.16b, v25.16b, v18.16b
  add x1, x1, #80
  ushl v11.4s, v17.4s, v6.4s
  ushr v24.4s, v26.4s, #12
  ushl v18.2d, v1.2d, v7.2d
  ushl v17.2d, v11.2d, v7.2d
  ldr q1, [x8, #64]
  add v15.4s, v27.4s, v4.4s
  ushl v26.4s, v19.4s, v6.4s
  ushl v16.4s, v30.4s, v6.4s
  usubw2 v9.4s, v24.4s, v10.8h
  ushl v16.2d, v16.2d, v7.2d
  tbl v0.16b, {v16.16b, v17.16b}, v0.16b
  ushl v19.2d, v26.2d, v7.2d
  str q0, [x0], #16
  ushl v10.4s, v31.4s, v6.4s
  cmhi v22.4s, v28.4s, v5.4s
  orr v11.16b, v25.16b, v22.16b
  ldr q30, [x8, #32]
  ushl v25.4s, v21.4s, v6.4s
  ushl v20.2d, v10.2d, v7.2d
  add v16.4s, v9.4s, v4.4s
  ushl v24.4s, v15.4s, v6.4s
  ushl v21.2d, v25.2d, v7.2d
  tbl v15.16b, {v17.16b, v18.16b, v19.16b}, v12.16b
  str q15, [x0], #16
  ushl v22.2d, v24.2d, v7.2d
  cmhi v14.4s, v9.4s, v5.4s
  tbl v0.16b, {v20.16b, v21.16b, v22.16b}, v13.16b
  tbl v17.16b, {v19.16b, v20.16b}, v30.16b
  str q17, [x0], #16
  cmhi v24.4s, v8.4s, v5.4s
  ushl v23.4s, v16.4s, v6.4s
  orr v16.16b, v11.16b, v29.16b
  ushl v23.2d, v23.2d, v7.2d
  tbl v9.16b, {v22.16b, v23.16b}, v1.16b
  str q0, [x0], #16
  orr v12.16b, v16.16b, v24.16b
  str q9, [x0], #16
  cmhi v8.4s, v27.4s, v5.4s
  orr v11.16b, v12.16b, v8.16b
  orr v0.16b, v11.16b, v14.16b
  subs x9, x9, #1
  b.ne Lfastpq_dsa_z_87_neon_loop3
  ext v31.16b, v0.16b, v0.16b, #8
  orr v16.16b, v0.16b, v31.16b
  cmtst v17.2d, v16.2d, v16.2d
  ushr v21.2d, v17.2d, #63
  umov x0, v21.d[0]
  ldp x29, x30, [sp, #0]
  ldp d8, d9, [sp, #16]
  ldp d10, d11, [sp, #32]
  ldp d12, d13, [sp, #48]
  ldp d14, d15, [sp, #64]
  add sp, sp, #80
  .cfi_def_cfa 31, 0
  .cfi_restore 29
  .cfi_restore 30
  .cfi_restore 72
  .cfi_restore 73
  .cfi_restore 74
  .cfi_restore 75
  .cfi_restore 76
  .cfi_restore 77
  .cfi_restore 78
  .cfi_restore 79
  ret
FASTP_END fastpq_dsa_z_87_neon

FASTP_TEXT fastpq_dsa_hint87_neon
/* e = gamma2 - x is summed in 32-bit words, from sums of seven terms in halfwords. The hint is 1 if e, unsigned, exceeds
 * 2 gamma2, less 1 where w1 is not 0. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_hint87_neon
  FASTP_ADR x7, Ldsa_windows_nonzero4
  movz w10, #64903
  movz x9, #8
  movi v0.2d, #0
  movk w10, #7, lsl #16
  dup v2.4s, w10
  .p2align 4
Lfastpq_dsa_hint87_neon_loop1:
  ldp q30, q29, [x1, #96]
  ldp q28, q3, [x1, #64]
  ldp q4, q19, [x1]
  sub v6.4s, v2.4s, v19.4s
  ldp q27, q22, [x1, #32]
  sub v21.4s, v2.4s, v28.4s
  mov x8, x4
  sub v18.4s, v2.4s, v22.4s
  sub v25.4s, v2.4s, v30.4s
  sub v22.4s, v2.4s, v3.4s
  sub v26.4s, v2.4s, v29.4s
  sub v17.4s, v2.4s, v27.4s
  movz x15, #8
  sub v5.4s, v2.4s, v4.4s
  .p2align 4
Lfastpq_dsa_hint87_neon_loop2:
  ldp x12, x10, [x8], #16
  add x14, x12, x3
  add x10, x10, x3
  ldp x16, x11, [x8], #16
  ldp x17, x13, [x8], #16
  add x13, x13, x3
  ldr x12, [x8], #8
  add x17, x17, x3
  add x5, x12, x3
  ldp q30, q4, [x10]
  ldp q27, q3, [x10, #32]
  ldp q31, q24, [x14]
  ldp q23, q20, [x14, #32]
  add v3.8h, v20.8h, v3.8h
  add v1.8h, v31.8h, v30.8h
  add x10, x16, x3
  ldp q29, q28, [x10]
  ldp q16, q20, [x10, #32]
  add v23.8h, v23.8h, v27.8h
  add v4.8h, v24.8h, v4.8h
  add x11, x11, x3
  add v1.8h, v1.8h, v29.8h
  add v30.8h, v3.8h, v20.8h
  ldp q7, q19, [x11]
  ldp q29, q31, [x11, #32]
  add v24.8h, v4.8h, v28.8h
  add v28.8h, v23.8h, v16.8h
  add v16.8h, v28.8h, v29.8h
  ldp q27, q28, [x17, #32]
  add v1.8h, v1.8h, v7.8h
  add v29.8h, v24.8h, v19.8h
  add v20.8h, v16.8h, v27.8h
  ldp q23, q27, [x17]
  add v24.8h, v29.8h, v27.8h
  ldp q4, q3, [x13]
  add v16.8h, v1.8h, v23.8h
  ldp q7, q19, [x5]
  add v30.8h, v30.8h, v31.8h
  add v24.8h, v24.8h, v3.8h
  add v23.8h, v16.8h, v4.8h
  add v27.8h, v23.8h, v7.8h
  ssubw2 v6.4s, v6.4s, v27.8h
  ldp q1, q31, [x13, #32]
  ldp q3, q16, [x5, #32]
  add v24.8h, v24.8h, v19.8h
  add v20.8h, v20.8h, v1.8h
  ssubw2 v18.4s, v18.4s, v24.8h
  add v28.8h, v30.8h, v28.8h
  add v30.8h, v28.8h, v31.8h
  ssubw v5.4s, v5.4s, v27.4h
  add v7.8h, v30.8h, v16.8h
  ssubw2 v26.4s, v26.4s, v7.8h
  ssubw v25.4s, v25.4s, v7.4h
  add v7.8h, v20.8h, v3.8h
  ssubw v17.4s, v17.4s, v24.4h
  ssubw v21.4s, v21.4s, v7.4h
  ssubw2 v22.4s, v22.4s, v7.8h
  subs x15, x15, #1
  b.ne Lfastpq_dsa_hint87_neon_loop2
  ldp x13, x5, [x8], #16
  ldr q7, [x2]
  movz w12, #65024
  add x2, x2, #16
  add x14, x13, x3
  add x15, x5, x3
  ldp q16, q28, [x7, #32]
  ldp x10, x16, [x8], #16
  ldp q1, q20, [x7]
  add x11, x10, x3
  movk w12, #7, lsl #16
  ldp q4, q29, [x14]
  add x17, x16, x3
  tbl v3.16b, {v7.16b}, v28.16b
  ldp q23, q30, [x15, #32]
  add x3, x3, #64
  tbl v27.16b, {v7.16b}, v20.16b
  tbl v31.16b, {v7.16b}, v16.16b
  ldp q16, q24, [x14, #32]
  tbl v19.16b, {v7.16b}, v1.16b
  add v23.8h, v16.8h, v23.8h
  add v30.8h, v24.8h, v30.8h
  ldp q20, q24, [x15]
  add v20.8h, v4.8h, v20.8h
  add v1.8h, v29.8h, v24.8h
  ldp q29, q4, [x11]
  ldp q16, q7, [x11, #32]
  add v23.8h, v23.8h, v16.8h
  ldp q24, q28, [x7, #64]
  cmtst v3.8h, v3.8h, v24.8h
  add v4.8h, v1.8h, v4.8h
  cmtst v1.8h, v31.8h, v24.8h
  ldp q16, q31, [x17]
  add v30.8h, v30.8h, v7.8h
  add v20.8h, v20.8h, v29.8h
  cmtst v27.8h, v27.8h, v24.8h
  dup v7.4s, w12
  add v29.8h, v4.8h, v31.8h
  saddw2 v31.4s, v7.4s, v27.8h
  add v16.8h, v20.8h, v16.8h
  ssubw2 v20.4s, v18.4s, v29.8h
  ssubw v18.4s, v5.4s, v16.4h
  cmtst v4.8h, v19.8h, v24.8h
  ldp q5, q24, [x17, #32]
  cmhi v31.4s, v20.4s, v31.4s
  add v20.8h, v23.8h, v5.8h
  add v19.8h, v30.8h, v24.8h
  ssubw2 v26.4s, v26.4s, v19.8h
  ssubw v24.4s, v25.4s, v19.4h
  saddw2 v19.4s, v7.4s, v3.8h
  saddw v23.4s, v7.4s, v27.4h
  ssubw2 v22.4s, v22.4s, v20.8h
  ssubw2 v27.4s, v6.4s, v16.8h
  ssubw v29.4s, v17.4s, v29.4h
  saddw v5.4s, v7.4s, v1.4h
  saddw2 v30.4s, v7.4s, v4.8h
  cmhi v27.4s, v27.4s, v30.4s
  saddw v4.4s, v7.4s, v4.4h
  saddw2 v16.4s, v7.4s, v1.8h
  cmhi v16.4s, v22.4s, v16.4s
  cmhi v23.4s, v29.4s, v23.4s
  ssubw v21.4s, v21.4s, v20.4h
  uzp1 v17.8h, v23.8h, v31.8h
  saddw v25.4s, v7.4s, v3.4h
  cmhi v6.4s, v18.4s, v4.4s
  cmhi v20.4s, v24.4s, v25.4s
  cmhi v26.4s, v26.4s, v19.4s
  uzp1 v18.8h, v6.8h, v27.8h
  uzp1 v23.16b, v18.16b, v17.16b
  sub v0.16b, v0.16b, v23.16b
  add x1, x1, #128
  cmhi v29.4s, v21.4s, v5.4s
  uzp1 v19.8h, v20.8h, v26.8h
  uzp1 v6.8h, v29.8h, v16.8h
  uzp1 v31.16b, v6.16b, v19.16b
  and v1.16b, v23.16b, v28.16b
  and v19.16b, v31.16b, v28.16b
  addp v24.16b, v1.16b, v19.16b
  addp v18.16b, v24.16b, v24.16b
  addp v21.16b, v18.16b, v18.16b
  str s21, [x0], #4
  sub v0.16b, v0.16b, v31.16b
  subs x9, x9, #1
  b.ne Lfastpq_dsa_hint87_neon_loop1
  uaddlv h30, v0.16b
  umov w0, v30.h[0]
  ret
FASTP_END fastpq_dsa_hint87_neon

FASTP_RODATA dsa_windows
  .p2align 6, 0
Ldsa_windows_shifts3:
  .short 0x0, 0xfffd, 0xfffa, 0xffff, 0xfffc, 0xfff9, 0xfffe, 0xfffb
  .p2align 6, 0
Ldsa_windows_index3:
  .byte 0x0, 0x1, 0x0, 0x1, 0x0, 0x1, 0x1, 0x2, 0x1, 0x2, 0x1, 0x2, 0x2, 0x2, 0x2, 0x2, 0x3, 0x4, 0x3, 0x4, 0x3, 0x4, 0x4, 0x5, 0x4, 0x5, 0x4, 0x5, 0x5, 0x5, 0x5, 0x5, 0x6, 0x7, 0x6, 0x7, 0x6, 0x7, 0x7, 0x8, 0x7, 0x8, 0x7, 0x8, 0x8, 0x8, 0x8, 0x8, 0x9, 0xa, 0x9, 0xa, 0x9, 0xa, 0xa, 0xb, 0xa, 0xb, 0xa, 0xb, 0xb, 0xb, 0xb, 0xb
  .byte 0xc, 0xd, 0xc, 0xd, 0xc, 0xd, 0xd, 0xe, 0xd, 0xe, 0xd, 0xe, 0xe, 0xe, 0xe, 0xe, 0xf, 0x10, 0xf, 0x10, 0xf, 0x10, 0x10, 0x11, 0x10, 0x11, 0x10, 0x11, 0x11, 0x11, 0x11, 0x11, 0x2, 0x3, 0x2, 0x3, 0x2, 0x3, 0x3, 0x4, 0x3, 0x4, 0x3, 0x4, 0x4, 0x4, 0x4, 0x4, 0x5, 0x6, 0x5, 0x6, 0x5, 0x6, 0x6, 0x7, 0x6, 0x7, 0x6, 0x7, 0x7, 0x7, 0x7, 0x7
  .byte 0x8, 0x9, 0x8, 0x9, 0x8, 0x9, 0x9, 0xa, 0x9, 0xa, 0x9, 0xa, 0xa, 0xa, 0xa, 0xa, 0xb, 0xc, 0xb, 0xc, 0xb, 0xc, 0xc, 0xd, 0xc, 0xd, 0xc, 0xd, 0xd, 0xd, 0xd, 0xd, 0xe, 0xf, 0xe, 0xf, 0xe, 0xf, 0xf, 0x10, 0xf, 0x10, 0xf, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1, 0x2, 0x1, 0x2, 0x1, 0x2, 0x2, 0x3, 0x2, 0x3, 0x2, 0x3, 0x3, 0x3, 0x3, 0x3
  .byte 0x4, 0x5, 0x4, 0x5, 0x4, 0x5, 0x5, 0x6, 0x5, 0x6, 0x5, 0x6, 0x6, 0x6, 0x6, 0x6, 0x7, 0x8, 0x7, 0x8, 0x7, 0x8, 0x8, 0x9, 0x8, 0x9, 0x8, 0x9, 0x9, 0x9, 0x9, 0x9, 0xa, 0xb, 0xa, 0xb, 0xa, 0xb, 0xb, 0xc, 0xb, 0xc, 0xb, 0xc, 0xc, 0xc, 0xc, 0xc, 0xd, 0xe, 0xd, 0xe, 0xd, 0xe, 0xe, 0xf, 0xe, 0xf, 0xe, 0xf, 0xf, 0xf, 0xf, 0xf
  .p2align 6, 0
Ldsa_windows_fields13:
  .byte 0x0, 0x1, 0x2, 0x3, 0x1, 0x2, 0x3, 0x4, 0x3, 0x4, 0x5, 0x6, 0x4, 0x5, 0x6, 0x7, 0x6, 0x7, 0x8, 0x9, 0x8, 0x9, 0xa, 0xb, 0x9, 0xa, 0xb, 0xc, 0xb, 0xc, 0xc, 0xc, 0x3, 0x4, 0x5, 0x6, 0x4, 0x5, 0x6, 0x7, 0x6, 0x7, 0x8, 0x9, 0x7, 0x8, 0x9, 0xa, 0x9, 0xa, 0xb, 0xc, 0xb, 0xc, 0xd, 0xe, 0xc, 0xd, 0xe, 0xf, 0xe, 0xf, 0xf, 0xf
  .byte 0x0, 0x0, 0x0, 0x0, 0xfb, 0x0, 0x0, 0x0, 0xfe, 0x0, 0x0, 0x0, 0xf9, 0x0, 0x0, 0x0, 0xfc, 0x0, 0x0, 0x0, 0xff, 0x0, 0x0, 0x0, 0xfa, 0x0, 0x0, 0x0, 0xfd, 0x0, 0x0, 0x0
  .p2align 6, 0
Ldsa_windows_fields18:
  .byte 0xff, 0x0, 0x1, 0x2, 0xff, 0x2, 0x3, 0x4, 0xff, 0x4, 0x5, 0x6, 0xff, 0x6, 0x7, 0x8, 0xff, 0x7, 0x8, 0x9, 0xff, 0x9, 0xa, 0xb, 0xff, 0xb, 0xc, 0xd, 0xff, 0xd, 0xe, 0xf, 0x6, 0x0, 0x0, 0x0, 0x4, 0x0, 0x0, 0x0, 0x2, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0
  .p2align 6, 0
Ldsa_windows_up18:
  .long 0xe, 0x0, 0xe, 0x0
  .p2align 6, 0
Ldsa_windows_down18:
  .quad 0xfffffffffffffff2, 0xfffffffffffffff6
  .p2align 6, 0
Ldsa_windows_squeeze36:
  .byte 0x0, 0x1, 0x2, 0x3, 0x4, 0x9, 0xa, 0xb, 0xc, 0x10, 0x11, 0x12, 0x13, 0x14, 0x19, 0x1a, 0xb, 0xc, 0x10, 0x11, 0x12, 0x13, 0x14, 0x19, 0x1a, 0x1b, 0x1c, 0x20, 0x21, 0x22, 0x23, 0x24, 0x9, 0xa, 0xb, 0xc, 0x10, 0x11, 0x12, 0x13, 0x14, 0x19, 0x1a, 0x1b, 0x1c, 0x20, 0x21, 0x22, 0x3, 0x4, 0x9, 0xa, 0xb, 0xc, 0x10, 0x11, 0x12, 0x13, 0x14, 0x19, 0x1a, 0x1b, 0x1c, 0x20
  .byte 0x1, 0x2, 0x3, 0x4, 0x9, 0xa, 0xb, 0xc, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x8, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x18, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x18, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x28, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x18, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff
  .byte 0xff, 0x8, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x18, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x8, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff
  .p2align 6, 0
Ldsa_windows_nonzero6:
  .byte 0x0, 0x1, 0x0, 0x1, 0x1, 0x2, 0x2, 0x3, 0x3, 0x4, 0x3, 0x4, 0x4, 0x5, 0x5, 0x6, 0x6, 0x7, 0x6, 0x7, 0x7, 0x8, 0x8, 0x9, 0x9, 0xa, 0x9, 0xa, 0xa, 0xb, 0xb, 0xc, 0xc, 0xd, 0xc, 0xd, 0xd, 0xe, 0xe, 0xf, 0xf, 0x10, 0xf, 0x10, 0x10, 0x11, 0x11, 0x12, 0x12, 0x13, 0x12, 0x13, 0x13, 0x14, 0x14, 0x15, 0x15, 0x16, 0x15, 0x16, 0x16, 0x17, 0x17, 0x18
  .byte 0x3f, 0x0, 0xc0, 0xf, 0xf0, 0x3, 0xfc, 0x0, 0x3f, 0x0, 0xc0, 0xf, 0xf0, 0x3, 0xfc, 0x0, 0x1, 0x2, 0x4, 0x8, 0x10, 0x20, 0x40, 0x80, 0x1, 0x2, 0x4, 0x8, 0x10, 0x20, 0x40, 0x80
  .p2align 6, 0
Ldsa_windows_fields20:
  .byte 0x0, 0x1, 0x2, 0x3, 0x2, 0x3, 0x4, 0x5, 0x5, 0x6, 0x7, 0x8, 0x7, 0x8, 0x9, 0x9, 0x6, 0x7, 0x8, 0x9, 0x8, 0x9, 0xa, 0xb, 0xb, 0xc, 0xd, 0xe, 0xd, 0xe, 0xf, 0xf, 0xc, 0x0, 0x0, 0x0, 0x8, 0x0, 0x0, 0x0, 0xc, 0x0, 0x0, 0x0, 0x8, 0x0, 0x0, 0x0
  .p2align 6, 0
Ldsa_windows_up20:
  .long 0xc, 0x0, 0xc, 0x0
  .p2align 6, 0
Ldsa_windows_down20:
  .quad 0xfffffffffffffff4, 0xfffffffffffffff4
  .p2align 6, 0
Ldsa_windows_squeeze40:
  .byte 0x0, 0x1, 0x2, 0x3, 0x4, 0x8, 0x9, 0xa, 0xb, 0xc, 0x10, 0x11, 0x12, 0x13, 0x14, 0x18, 0x9, 0xa, 0xb, 0xc, 0x10, 0x11, 0x12, 0x13, 0x14, 0x18, 0x19, 0x1a, 0x1b, 0x1c, 0x20, 0x21, 0x2, 0x3, 0x4, 0x8, 0x9, 0xa, 0xb, 0xc, 0x10, 0x11, 0x12, 0x13, 0x14, 0x18, 0x19, 0x1a, 0xb, 0xc, 0x10, 0x11, 0x12, 0x13, 0x14, 0x18, 0x19, 0x1a, 0x1b, 0x1c, 0x20, 0x21, 0x22, 0x23
  .byte 0x4, 0x8, 0x9, 0xa, 0xb, 0xc, 0x10, 0x11, 0x12, 0x13, 0x14, 0x18, 0x19, 0x1a, 0x1b, 0x1c
  .p2align 6, 0
Ldsa_windows_nonzero4:
  .byte 0x0, 0x1, 0x0, 0x1, 0x1, 0x2, 0x1, 0x2, 0x2, 0x3, 0x2, 0x3, 0x3, 0x4, 0x3, 0x4, 0x4, 0x5, 0x4, 0x5, 0x5, 0x6, 0x5, 0x6, 0x6, 0x7, 0x6, 0x7, 0x7, 0x8, 0x7, 0x8, 0x8, 0x9, 0x8, 0x9, 0x9, 0xa, 0x9, 0xa, 0xa, 0xb, 0xa, 0xb, 0xb, 0xc, 0xb, 0xc, 0xc, 0xd, 0xc, 0xd, 0xd, 0xe, 0xd, 0xe, 0xe, 0xf, 0xe, 0xf, 0xf, 0x10, 0xf, 0x10
  .byte 0xf, 0x0, 0xf0, 0x0, 0xf, 0x0, 0xf0, 0x0, 0xf, 0x0, 0xf0, 0x0, 0xf, 0x0, 0xf0, 0x0, 0x1, 0x2, 0x4, 0x8, 0x10, 0x20, 0x40, 0x80, 0x1, 0x2, 0x4, 0x8, 0x10, 0x20, 0x40, 0x80
FASTP_TEXT
