#include "fastp_asm_a64.h"
/* Written by gen/main.py.
 * ML-DSA on Neon. */

FASTP_TEXT fastpq_dsa_key_end_wide
/* With t in [0, q): t1 = (t + 4095) >> 13, and 4096 - t0 = 4096 - t modulo 2^13. From -w at x9 and s2 at x8 to t1 at x6 and t0 at x7. */
  .p2align 6
FASTP_STATIC fastpq_dsa_key_end_wide
  movz w14, #65535
  movz w12, #57345
  FASTP_ADR x13, Ldsa_wide_down26
  movz x10, #4
  movz w17, #4095
  dup v0.4s, w17
  FASTP_ADR x15, Ldsa_wide_squeeze52
  ldr q6, [x13]
  movk w14, #1023, lsl #16
  movk w12, #127, lsl #16
  dup v1.4s, w12
  FASTP_ADR x13, Ldsa_wide_up20
  FASTP_ADR x11, Ldsa_wide_down20
  FASTP_ADR x17, Ldsa_wide_up26
  dup v2.4s, w14
  FASTP_ADR x14, Ldsa_wide_squeeze40
  ldr q4, [x11]
  ldr q3, [x13]
  ldr q5, [x17]
  .p2align 4
Lfastpq_dsa_key_end_wide_loop1:
  ldp q9, q10, [x8]
  ldp q14, q22, [x9]
  ldp q7, q29, [x9, #768]
  sxtl v17.8h, v10.8b
  sxtl v12.8h, v9.8b
  sxtl2 v27.8h, v10.16b
  ssubw v8.4s, v22.4s, v17.4h
  ssubw v16.4s, v14.4s, v12.4h
  ssubw2 v21.4s, v29.4s, v27.8h
  sxtl2 v25.8h, v9.16b
  ssubw2 v14.4s, v7.4s, v25.8h
  neg v9.4s, v14.4s
  add v14.4s, v9.4s, v1.4s
  neg v18.4s, v8.4s
  umin v19.4s, v9.4s, v14.4s
  ldp q31, q30, [x8, #32]
  sxtl2 v23.8h, v31.16b
  ldp q29, q28, [x9, #256]
  ssubw2 v24.4s, v29.4s, v12.8h
  ldp q13, q26, [x9, #512]
  ssubw v15.4s, v26.4s, v27.4h
  neg v9.4s, v16.4s
  add v19.4s, v19.4s, v0.4s
  neg v14.4s, v24.4s
  add v12.4s, v14.4s, v1.4s
  ssubw v20.4s, v13.4s, v25.4h
  add v22.4s, v9.4s, v1.4s
  ssubw2 v28.4s, v28.4s, v17.8h
  neg v11.4s, v28.4s
  neg v24.4s, v20.4s
  add v25.4s, v11.4s, v1.4s
  sxtl v27.8h, v30.8b
  add x9, x9, #32
  add v13.4s, v18.4s, v1.4s
  umin v13.4s, v18.4s, v13.4s
  neg v7.4s, v21.4s
  add v16.4s, v24.4s, v1.4s
  umin v29.4s, v24.4s, v16.4s
  ldp q24, q26, [x9, #768]
  ldp q8, q20, [x9]
  add v17.4s, v29.4s, v0.4s
  uzp2 v16.4s, v17.4s, v19.4s
  umin v21.4s, v14.4s, v12.4s
  sxtl2 v12.8h, v30.16b
  ldp q30, q28, [x9, #512]
  neg v10.4s, v15.4s
  umin v18.4s, v9.4s, v22.4s
  ssubw v28.4s, v28.4s, v12.4h
  add v15.4s, v21.4s, v0.4s
  add v22.4s, v10.4s, v1.4s
  sxtl v21.8h, v31.8b
  ldp q31, q29, [x9, #256]
  ssubw2 v9.4s, v24.4s, v23.8h
  umin v10.4s, v10.4s, v22.4s
  ssubw v24.4s, v8.4s, v21.4h
  add v18.4s, v18.4s, v0.4s
  add v14.4s, v7.4s, v1.4s
  umin v14.4s, v7.4s, v14.4s
  ssubw v22.4s, v30.4s, v23.4h
  neg v7.4s, v9.4s
  umin v11.4s, v11.4s, v25.4s
  add v13.4s, v13.4s, v0.4s
  uzp2 v8.4s, v18.4s, v15.4s
  ushr v23.4s, v17.4s, #13
  add v10.4s, v10.4s, v0.4s
  uzp1 v9.4s, v18.4s, v15.4s
  ssubw2 v25.4s, v29.4s, v27.8h
  uzp1 v29.4s, v17.4s, v19.4s
  sli v29.4s, v16.4s, #13
  add v16.4s, v14.4s, v0.4s
  add v11.4s, v11.4s, v0.4s
  sli v9.4s, v8.4s, #13
  add v17.4s, v7.4s, v1.4s
  ssubw2 v30.4s, v31.4s, v21.8h
  neg v30.4s, v30.4s
  ushr v21.4s, v19.4s, #13
  umin v19.4s, v7.4s, v17.4s
  ushr v7.4s, v15.4s, #13
  ushr v17.4s, v18.4s, #13
  neg v22.4s, v22.4s
  uzp1 v14.4s, v17.4s, v7.4s
  neg v28.4s, v28.4s
  uzp2 v8.4s, v23.4s, v21.4s
  ssubw v20.4s, v20.4s, v27.4h
  add v15.4s, v22.4s, v1.4s
  umin v15.4s, v22.4s, v15.4s
  bic v27.16b, v2.16b, v9.16b
  add v31.4s, v15.4s, v0.4s
  uzp2 v18.4s, v17.4s, v7.4s
  sli v14.4s, v18.4s, #10
  ushl v7.4s, v14.4s, v3.4s
  uzp1 v9.4s, v23.4s, v21.4s
  bic v29.16b, v2.16b, v29.16b
  add v18.4s, v19.4s, v0.4s
  add v19.4s, v28.4s, v1.4s
  add v21.4s, v30.4s, v1.4s
  neg v22.4s, v24.4s
  uzp1 v15.4s, v13.4s, v11.4s
  uzp2 v14.4s, v10.4s, v16.4s
  ushr v17.4s, v16.4s, #13
  add v24.4s, v22.4s, v1.4s
  ushr v23.4s, v10.4s, #13
  uzp1 v10.4s, v10.4s, v16.4s
  umin v28.4s, v28.4s, v19.4s
  ssubw2 v12.4s, v26.4s, v12.8h
  umin v26.4s, v30.4s, v21.4s
  ushr v21.4s, v13.4s, #13
  add v26.4s, v26.4s, v0.4s
  ushl v29.4s, v29.4s, v5.4s
  ushr v30.4s, v11.4s, #13
  uzp2 v19.4s, v13.4s, v11.4s
  sli v10.4s, v14.4s, #13
  umin v11.4s, v22.4s, v24.4s
  uzp2 v16.4s, v21.4s, v30.4s
  uzp2 v13.4s, v23.4s, v17.4s
  add v14.4s, v11.4s, v0.4s
  uzp1 v22.4s, v23.4s, v17.4s
  sli v9.4s, v8.4s, #10
  sli v15.4s, v19.4s, #13
  uzp1 v8.4s, v21.4s, v30.4s
  neg v23.4s, v12.4s
  bic v24.16b, v2.16b, v10.16b
  sli v8.4s, v16.4s, #10
  add x9, x9, #32
  bic v17.16b, v2.16b, v15.16b
  ushl v21.4s, v27.4s, v5.4s
  ushr v27.4s, v26.4s, #13
  neg v19.4s, v20.4s
  sli v22.4s, v13.4s, #10
  neg v25.4s, v25.4s
  ldr q20, [x15, #112]
  uzp2 v30.4s, v14.4s, v26.4s
  ushl v10.4s, v22.4s, v3.4s
  add v16.4s, v23.4s, v1.4s
  ushl v22.2d, v29.2d, v6.2d
  uzp1 v26.4s, v14.4s, v26.4s
  sli v26.4s, v30.4s, #13
  ushr v11.4s, v14.4s, #13
  uzp2 v12.4s, v11.4s, v27.4s
  uzp1 v15.4s, v31.4s, v18.4s
  ushl v29.4s, v17.4s, v5.4s
  uzp1 v11.4s, v11.4s, v27.4s
  uzp2 v13.4s, v31.4s, v18.4s
  sli v15.4s, v13.4s, #13
  ushl v27.4s, v9.4s, v3.4s
  ushl v9.4s, v8.4s, v3.4s
  ushr v8.4s, v31.4s, #13
  add v14.4s, v19.4s, v1.4s
  umin v23.4s, v23.4s, v16.4s
  ushl v21.2d, v21.2d, v6.2d
  ushl v24.4s, v24.4s, v5.4s
  add v13.4s, v23.4s, v0.4s
  ldr q30, [x14, #16]
  umin v14.4s, v19.4s, v14.4s
  ushl v10.2d, v10.2d, v4.2d
  add v16.4s, v25.4s, v1.4s
  ushr v18.4s, v18.4s, #13
  bic v26.16b, v2.16b, v26.16b
  sli v11.4s, v12.4s, #10
  add v28.4s, v28.4s, v0.4s
  ushl v31.4s, v26.4s, v5.4s
  uzp2 v26.4s, v8.4s, v18.4s
  uzp1 v12.4s, v8.4s, v18.4s
  umin v19.4s, v25.4s, v16.4s
  sli v12.4s, v26.4s, #10
  add v25.4s, v14.4s, v0.4s
  ldr q26, [x15]
  ushl v9.2d, v9.2d, v4.2d
  ushl v11.4s, v11.4s, v3.4s
  ushl v8.2d, v27.2d, v4.2d
  tbl v16.16b, {v21.16b, v22.16b}, v20.16b
  ldr q20, [x14]
  add v18.4s, v19.4s, v0.4s
  ushr v27.4s, v18.4s, #13
  ushr v17.4s, v25.4s, #13
  tbl v30.16b, {v8.16b, v9.16b, v10.16b}, v30.16b
  bic v9.16b, v2.16b, v15.16b
  uzp1 v19.4s, v17.4s, v27.4s
  ushl v23.2d, v29.2d, v6.2d
  ushl v7.2d, v7.2d, v4.2d
  tbl v26.16b, {v21.16b, v22.16b}, v26.16b
  ldr q29, [x15, #144]
  ushl v24.2d, v24.2d, v6.2d
  tbl v15.16b, {v23.16b, v24.16b}, v29.16b
  tbl v8.16b, {v7.16b, v8.16b}, v20.16b
  uzp2 v14.4s, v28.4s, v13.4s
  uzp1 v21.4s, v28.4s, v13.4s
  sli v21.4s, v14.4s, #13
  bic v29.16b, v2.16b, v21.16b
  uzp2 v20.4s, v17.4s, v27.4s
  ushr v17.4s, v13.4s, #13
  ushl v21.4s, v29.4s, v5.4s
  uzp1 v7.4s, v25.4s, v18.4s
  ushl v29.4s, v12.4s, v3.4s
  orr v27.16b, v26.16b, v16.16b
  ushl v16.4s, v9.4s, v5.4s
  ushl v26.2d, v16.2d, v6.2d
  add x8, x8, #64
  ldr q12, [x15, #128]
  tbl v16.16b, {v22.16b, v23.16b}, v12.16b
  ushl v12.2d, v29.2d, v4.2d
  uzp2 v14.4s, v25.4s, v18.4s
  str q8, [x6], #16
  ushl v25.2d, v31.2d, v6.2d
  sli v7.4s, v14.4s, #13
  ldr q18, [x15, #16]
  tbl v18.16b, {v22.16b, v23.16b}, v18.16b
  ldr q13, [x15, #32]
  bic v14.16b, v2.16b, v7.16b
  ldr q31, [x14, #32]
  ushl v11.2d, v11.2d, v4.2d
  tbl v8.16b, {v10.16b, v11.16b}, v31.16b
  ushr v28.4s, v28.4s, #13
  uzp2 v7.4s, v28.4s, v17.4s
  str q27, [x7], #16
  ldr q22, [x15, #80]
  ushl v14.4s, v14.4s, v5.4s
  orr v18.16b, v18.16b, v16.16b
  ldr q29, [x15, #176]
  uzp1 v9.4s, v28.4s, v17.4s
  ushl v27.2d, v14.2d, v6.2d
  ushl v28.2d, v21.2d, v6.2d
  tbl v31.16b, {v23.16b, v24.16b}, v13.16b
  ldr q16, [x15, #64]
  ldr q21, [x15, #48]
  tbl v16.16b, {v25.16b, v26.16b, v27.16b}, v16.16b
  tbl v26.16b, {v25.16b, v26.16b, v27.16b}, v29.16b
  sli v19.4s, v20.4s, #10
  ldr q14, [x15, #192]
  ushl v20.4s, v19.4s, v3.4s
  ldr q10, [x14, #48]
  ldr q23, [x15, #160]
  tbl v17.16b, {v24.16b, v25.16b}, v23.16b
  str q30, [x6], #16
  tbl v22.16b, {v27.16b, v28.16b}, v22.16b
  orr v15.16b, v31.16b, v15.16b
  ldr q23, [x15, #208]
  sli v9.4s, v7.4s, #10
  ushl v13.2d, v20.2d, v4.2d
  tbl v29.16b, {v11.16b, v12.16b, v13.16b}, v10.16b
  tbl v21.16b, {v24.16b, v25.16b}, v21.16b
  ldr q10, [x15, #96]
  str q8, [x6], #16
  str q29, [x6], #16
  orr v24.16b, v21.16b, v17.16b
  tbl v10.16b, {v28.16b}, v10.16b
  tbl v31.16b, {v27.16b, v28.16b}, v14.16b
  tbl v30.16b, {v28.16b}, v23.16b
  str q18, [x7], #16
  str q15, [x7], #16
  str q24, [x7], #16
  ldr q17, [x14, #64]
  ushl v11.4s, v9.4s, v3.4s
  orr v31.16b, v22.16b, v31.16b
  ushl v14.2d, v11.2d, v4.2d
  orr v16.16b, v16.16b, v26.16b
  tbl v8.16b, {v13.16b, v14.16b}, v17.16b
  str q16, [x7], #16
  str q31, [x7], #16
  str q8, [x6], #16
  orr v11.16b, v10.16b, v30.16b
  str d11, [x7], #8
  subs x10, x10, #1
  b.ne Lfastpq_dsa_key_end_wide_loop1
  ret
FASTP_END fastpq_dsa_key_end_wide

FASTP_TEXT fastpq_dsa_plain_head_wide
/* The first NTT layers for the 32-bit words at x7, stored to x6. */
  .p2align 6
FASTP_STATIC fastpq_dsa_plain_head_wide
  FASTP_ADR x8, Ldsa_wide_head
  movz x9, #4
  ldr q0, [x8]
  .p2align 4
Lfastpq_dsa_plain_head_wide_loop1:
  ldr q25, [x7, #832]
  ldr q2, [x7, #896]
  ldr q24, [x7, #960]
  sqrdmulh v30.4s, v24.4s, v0.s[3]
  mul v17.4s, v24.4s, v0.s[2]
  sqrdmulh v20.4s, v25.4s, v0.s[3]
  sqrdmulh v3.4s, v2.4s, v0.s[3]
  mul v19.4s, v25.4s, v0.s[2]
  ldr q31, [x7, #320]
  ldr q18, [x7, #768]
  mls v17.4s, v30.4s, v0.s[0]
  ldr q6, [x7, #512]
  ldr q26, [x7, #192]
  mul v5.4s, v6.4s, v0.s[2]
  mul v23.4s, v2.4s, v0.s[2]
  ldr q22, [x7, #640]
  ldr q2, [x7, #384]
  ldr q21, [x7, #576]
  mul v30.4s, v21.4s, v0.s[2]
  ldr q16, [x7, #704]
  ldr q7, [x7, #448]
  add v27.4s, v7.4s, v17.4s
  sqrdmulh v29.4s, v6.4s, v0.s[3]
  sub v25.4s, v7.4s, v17.4s
  ldr q28, [x8, #16]
  mul v4.4s, v27.4s, v28.s[0]
  mls v23.4s, v3.4s, v0.s[0]
  sqrdmulh v6.4s, v16.4s, v0.s[3]
  sqrdmulh v24.4s, v18.4s, v0.s[3]
  mul v17.4s, v16.4s, v0.s[2]
  mul v16.4s, v18.4s, v0.s[2]
  sqrdmulh v1.4s, v21.4s, v0.s[3]
  mls v19.4s, v20.4s, v0.s[0]
  sqrdmulh v3.4s, v22.4s, v0.s[3]
  mls v16.4s, v24.4s, v0.s[0]
  mls v17.4s, v6.4s, v0.s[0]
  sqrdmulh v27.4s, v27.4s, v28.s[1]
  add v21.4s, v2.4s, v23.4s
  add v20.4s, v31.4s, v19.4s
  mul v18.4s, v20.4s, v28.s[0]
  sub v24.4s, v2.4s, v23.4s
  sub v31.4s, v31.4s, v19.4s
  ldr q2, [x7]
  sqrdmulh v7.4s, v20.4s, v28.s[1]
  mul v19.4s, v21.4s, v28.s[0]
  mls v4.4s, v27.4s, v0.s[0]
  ldr q6, [x7, #256]
  sub v23.4s, v6.4s, v16.4s
  ldr q20, [x7, #64]
  mls v18.4s, v7.4s, v0.s[0]
  mls v5.4s, v29.4s, v0.s[0]
  add v29.4s, v6.4s, v16.4s
  mls v30.4s, v1.4s, v0.s[0]
  sub v27.4s, v20.4s, v30.4s
  add v7.4s, v20.4s, v30.4s
  mul v30.4s, v22.4s, v0.s[2]
  add v20.4s, v2.4s, v5.4s
  sub v16.4s, v2.4s, v5.4s
  sqrdmulh v5.4s, v25.4s, v28.s[3]
  sqrdmulh v22.4s, v21.4s, v28.s[1]
  mul v2.4s, v25.4s, v28.s[2]
  mul v25.4s, v24.4s, v28.s[2]
  mul v21.4s, v23.4s, v28.s[2]
  add v1.4s, v26.4s, v17.4s
  mls v30.4s, v3.4s, v0.s[0]
  sub v6.4s, v26.4s, v17.4s
  ldr q17, [x7, #128]
  add v26.4s, v17.4s, v30.4s
  sqrdmulh v3.4s, v29.4s, v28.s[1]
  mls v19.4s, v22.4s, v0.s[0]
  mul v22.4s, v29.4s, v28.s[0]
  sqrdmulh v24.4s, v24.4s, v28.s[3]
  mls v22.4s, v3.4s, v0.s[0]
  mls v25.4s, v24.4s, v0.s[0]
  sub v17.4s, v17.4s, v30.4s
  add v30.4s, v1.4s, v4.4s
  mls v2.4s, v5.4s, v0.s[0]
  sqrdmulh v23.4s, v23.4s, v28.s[3]
  sub v1.4s, v1.4s, v4.4s
  sub v5.4s, v26.4s, v19.4s
  mls v21.4s, v23.4s, v0.s[0]
  sub v23.4s, v16.4s, v21.4s
  mul v3.4s, v31.4s, v28.s[2]
  add v24.4s, v26.4s, v19.4s
  ldr q26, [x8, #32]
  sqrdmulh v29.4s, v30.4s, v26.s[1]
  sqrdmulh v31.4s, v31.4s, v28.s[3]
  add v28.4s, v17.4s, v25.4s
  sub v4.4s, v6.4s, v2.4s
  sub v17.4s, v17.4s, v25.4s
  mul v30.4s, v30.4s, v26.s[0]
  mls v30.4s, v29.4s, v0.s[0]
  mul v19.4s, v24.4s, v26.s[0]
  sqrdmulh v29.4s, v24.4s, v26.s[1]
  sqrdmulh v24.4s, v1.4s, v26.s[3]
  mls v3.4s, v31.4s, v0.s[0]
  sub v31.4s, v7.4s, v18.4s
  add v18.4s, v7.4s, v18.4s
  mls v19.4s, v29.4s, v0.s[0]
  add v29.4s, v6.4s, v2.4s
  add v2.4s, v20.4s, v22.4s
  sub v7.4s, v27.4s, v3.4s
  add v25.4s, v27.4s, v3.4s
  sub v6.4s, v20.4s, v22.4s
  ldr q3, [x8, #48]
  sqrdmulh v22.4s, v5.4s, v26.s[3]
  sqrdmulh v27.4s, v29.4s, v3.s[1]
  mul v29.4s, v29.4s, v3.s[0]
  mul v1.4s, v1.4s, v26.s[2]
  mls v29.4s, v27.4s, v0.s[0]
  mls v1.4s, v24.4s, v0.s[0]
  mul v26.4s, v5.4s, v26.s[2]
  add v5.4s, v16.4s, v21.4s
  sqrdmulh v27.4s, v4.4s, v3.s[3]
  add v16.4s, v25.4s, v29.4s
  sub v20.4s, v18.4s, v30.4s
  mls v26.4s, v22.4s, v0.s[0]
  mul v21.4s, v4.4s, v3.s[2]
  add v18.4s, v18.4s, v30.4s
  sub v30.4s, v31.4s, v1.4s
  sqrdmulh v4.4s, v28.4s, v3.s[1]
  add v24.4s, v31.4s, v1.4s
  mul v1.4s, v17.4s, v3.s[2]
  ldr q22, [x8, #64]
  sub v31.4s, v2.4s, v19.4s
  mls v21.4s, v27.4s, v0.s[0]
  mul v27.4s, v28.4s, v3.s[0]
  sqrdmulh v3.4s, v17.4s, v3.s[3]
  mul v17.4s, v18.4s, v22.s[0]
  sqrdmulh v18.4s, v18.4s, v22.s[1]
  add x7, x7, #16
  mls v17.4s, v18.4s, v0.s[0]
  add v18.4s, v2.4s, v19.4s
  add v28.4s, v7.4s, v21.4s
  sub v25.4s, v25.4s, v29.4s
  add v2.4s, v18.4s, v17.4s
  mul v19.4s, v20.4s, v22.s[2]
  mls v27.4s, v4.4s, v0.s[0]
  sub v29.4s, v18.4s, v17.4s
  ldr q18, [x8, #80]
  stp q2, q29, [x6]
  sqrdmulh v29.4s, v20.4s, v22.s[3]
  sqrdmulh v17.4s, v24.4s, v18.s[1]
  mls v1.4s, v3.4s, v0.s[0]
  mul v22.4s, v24.4s, v18.s[0]
  mls v19.4s, v29.4s, v0.s[0]
  sub v4.4s, v6.4s, v26.4s
  mls v22.4s, v17.4s, v0.s[0]
  sub v17.4s, v31.4s, v19.4s
  add v29.4s, v6.4s, v26.4s
  sub v26.4s, v29.4s, v22.4s
  ldr q3, [x8, #96]
  mul v2.4s, v25.4s, v3.s[2]
  sqrdmulh v24.4s, v30.4s, v18.s[3]
  sqrdmulh v6.4s, v25.4s, v3.s[3]
  mls v2.4s, v6.4s, v0.s[0]
  add v20.4s, v29.4s, v22.4s
  stp q20, q26, [x6, #64]
  mul v6.4s, v30.4s, v18.s[2]
  add v22.4s, v31.4s, v19.4s
  add v19.4s, v23.4s, v1.4s
  add v18.4s, v5.4s, v27.4s
  mls v6.4s, v24.4s, v0.s[0]
  sub v30.4s, v7.4s, v21.4s
  mul v24.4s, v16.4s, v3.s[0]
  add v29.4s, v4.4s, v6.4s
  sub v31.4s, v23.4s, v1.4s
  sqrdmulh v25.4s, v16.4s, v3.s[1]
  ldr q1, [x8, #112]
  sqrdmulh v23.4s, v30.4s, v1.s[3]
  sub v26.4s, v4.4s, v6.4s
  mls v24.4s, v25.4s, v0.s[0]
  add v20.4s, v18.4s, v24.4s
  sub v25.4s, v18.4s, v24.4s
  mul v7.4s, v30.4s, v1.s[2]
  sub v5.4s, v5.4s, v27.4s
  sqrdmulh v24.4s, v28.4s, v1.s[1]
  mls v7.4s, v23.4s, v0.s[0]
  sub v4.4s, v31.4s, v7.4s
  mul v23.4s, v28.4s, v1.s[0]
  add v6.4s, v5.4s, v2.4s
  stp q29, q26, [x6, #96]
  mls v23.4s, v24.4s, v0.s[0]
  sub v27.4s, v19.4s, v23.4s
  stp q22, q17, [x6, #32]
  add v31.4s, v31.4s, v7.4s
  stp q31, q4, [x6, #224]
  add v19.4s, v19.4s, v23.4s
  stp q19, q27, [x6, #192]
  sub v23.4s, v5.4s, v2.4s
  stp q20, q25, [x6, #128]
  stp q6, q23, [x6, #160]
  add x6, x6, #256
  subs x9, x9, #1
  b.ne Lfastpq_dsa_plain_head_wide_loop1
  ret
FASTP_END fastpq_dsa_plain_head_wide

FASTP_TEXT fastpq_dsa_ntt_small_wide
/* The negated NTT of s, bounded by 4.1 q in absolute value. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_ntt_small_wide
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
  movi v0.2d, #0
  add x3, x2, #1024
  movz x4, #16
  .p2align 4
Lfastpq_dsa_ntt_small_wide_loop1:
  ldr q1, [x1], #16
  ssubl v2.8h, v0.8b, v1.8b
  ssubl2 v1.8h, v0.16b, v1.16b
  sxtl v3.4s, v2.4h
  sxtl2 v2.4s, v2.8h
  sxtl v4.4s, v1.4h
  sxtl2 v1.4s, v1.8h
  stp q3, q2, [x3], #32
  stp q4, q1, [x3], #32
  subs x4, x4, #1
  b.ne Lfastpq_dsa_ntt_small_wide_loop1
  mov x6, x2
  add x7, x2, #1024
  bl fastpq_dsa_plain_head_wide
  mov x6, x0
  mov x7, x2
  bl fastpq_dsa_forward_tail_wide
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
FASTP_END fastpq_dsa_ntt_small_wide

FASTP_TEXT fastpq_dsa_prepare_t1_wide
/* The negated NTT of t1 2^13, bounded by 5.1 q in absolute value. For public data. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_prepare_t1_wide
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
  FASTP_ADR x3, Ldsa_wide_fields10
  movz w11, #57344
  add x5, x2, #1024
  ldp q0, q1, [x3]
  movk w11, #127, lsl #16
  dup v3.4s, w11
  ldr q2, [x3, #32]
  movz x6, #16
  .p2align 4
Lfastpq_dsa_prepare_t1_wide_loop1:
  ldur d9, [x1, #10]
  ldur d7, [x1, #12]
  ldr d10, [x1]
  tbl v15.16b, {v10.16b}, v0.16b
  ldur d30, [x1, #5]
  tbl v4.16b, {v9.16b}, v0.16b
  add x1, x1, #20
  tbl v8.16b, {v7.16b}, v1.16b
  ushl v29.4s, v15.4s, v2.4s
  tbl v21.16b, {v30.16b}, v0.16b
  and v31.16b, v29.16b, v3.16b
  ushl v20.4s, v4.4s, v2.4s
  neg v9.4s, v31.4s
  ushl v30.4s, v21.4s, v2.4s
  and v24.16b, v30.16b, v3.16b
  ushl v6.4s, v8.4s, v2.4s
  neg v18.4s, v24.4s
  stp q9, q18, [x5], #32
  and v22.16b, v20.16b, v3.16b
  neg v26.4s, v22.4s
  and v8.16b, v6.16b, v3.16b
  neg v10.4s, v8.4s
  stp q26, q10, [x5], #32
  subs x6, x6, #1
  b.ne Lfastpq_dsa_prepare_t1_wide_loop1
  mov x6, x2
  add x7, x2, #1024
  bl fastpq_dsa_plain_head_wide
  mov x6, x0
  mov x7, x2
  bl fastpq_dsa_forward_tail_wide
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
FASTP_END fastpq_dsa_prepare_t1_wide

FASTP_TEXT fastpq_dsa_forward_tail_wide
/* The NTT layers on b3..b0, from the 1024 bytes at x7 to the hat at x6. Each layer adds at most 0.51 q. */
  .p2align 6
FASTP_STATIC fastpq_dsa_forward_tail_wide
  movz x10, #4
  movz w8, #57345
  FASTP_ADR x9, Ldsa_wide_tail
  movk w8, #127, lsl #16
  dup v0.4s, w8
  .p2align 4
Lfastpq_dsa_forward_tail_wide_loop1:
  ldp q29, q8, [x7, #768]
  ldr d5, [x9]
  ldr d9, [x9, #160]
  sqrdmulh v25.4s, v29.4s, v5.s[1]
  mul v7.4s, v29.4s, v5.s[0]
  ldr d28, [x9, #160]
  ldp q27, q18, [x7, #512]
  ldr d26, [x9, #480]
  mul v5.4s, v18.4s, v28.s[0]
  ldp q16, q20, [x7, #800]
  mul v6.4s, v8.4s, v9.s[0]
  sqrdmulh v24.4s, v8.4s, v9.s[1]
  ldr d30, [x9]
  ldr d9, [x9, #320]
  mls v7.4s, v25.4s, v0.4s
  mul v17.4s, v27.4s, v30.s[0]
  ldr d8, [x9, #320]
  sqrdmulh v25.4s, v16.4s, v9.s[1]
  mul v31.4s, v16.4s, v9.s[0]
  ldp q3, q1, [x7, #544]
  mls v6.4s, v24.4s, v0.4s
  sqrdmulh v9.4s, v18.4s, v28.s[1]
  sqrdmulh v4.4s, v20.4s, v26.s[1]
  sqrdmulh v30.4s, v27.4s, v30.s[1]
  ldr d27, [x9, #480]
  mul v29.4s, v20.4s, v26.s[0]
  sqrdmulh v24.4s, v3.4s, v8.s[1]
  ldp q2, q22, [x7, #256]
  mls v31.4s, v25.4s, v0.4s
  add v26.4s, v2.4s, v7.4s
  mls v17.4s, v30.4s, v0.4s
  sub v21.4s, v2.4s, v7.4s
  ldr d16, [x9, #16]
  sqrdmulh v20.4s, v26.4s, v16.s[1]
  mul v19.4s, v1.4s, v27.s[0]
  ldp q30, q7, [x7]
  mul v2.4s, v3.4s, v8.s[0]
  sqrdmulh v8.4s, v1.4s, v27.s[1]
  ldp q28, q18, [x7, #288]
  mls v5.4s, v9.4s, v0.4s
  mls v19.4s, v8.4s, v0.4s
  mul v8.4s, v26.4s, v16.s[0]
  sub v23.4s, v30.4s, v17.4s
  ldr d16, [x9, #24]
  add v3.4s, v22.4s, v6.4s
  sub v6.4s, v22.4s, v6.4s
  ldr d27, [x9, #184]
  sub v26.4s, v28.4s, v31.4s
  sqrdmulh v9.4s, v21.4s, v16.s[1]
  mls v29.4s, v4.4s, v0.4s
  add v22.4s, v30.4s, v17.4s
  ldr d4, [x9, #336]
  mul v17.4s, v21.4s, v16.s[0]
  mls v8.4s, v20.4s, v0.4s
  mls v17.4s, v9.4s, v0.4s
  mls v2.4s, v24.4s, v0.4s
  add v21.4s, v28.4s, v31.4s
  sub v30.4s, v7.4s, v5.4s
  add v20.4s, v22.4s, v8.4s
  ldr d1, [x9, #344]
  ldr d25, [x9, #176]
  sqrdmulh v28.4s, v3.4s, v25.s[1]
  add v16.4s, v23.4s, v17.4s
  sqrdmulh v24.4s, v6.4s, v27.s[1]
  mul v31.4s, v3.4s, v25.s[0]
  sub v9.4s, v23.4s, v17.4s
  add v3.4s, v7.4s, v5.4s
  mls v31.4s, v28.4s, v0.4s
  trn2 v17.2d, v16.2d, v9.2d
  sqrdmulh v28.4s, v21.4s, v4.s[1]
  sub v23.4s, v22.4s, v8.4s
  trn2 v7.2d, v20.2d, v23.2d
  mul v22.4s, v21.4s, v4.s[0]
  ldp q4, q5, [x7, #32]
  add v21.4s, v3.4s, v31.4s
  trn1 v25.2d, v20.2d, v23.2d
  mul v27.4s, v6.4s, v27.s[0]
  mls v22.4s, v28.4s, v0.4s
  sub v28.4s, v4.4s, v2.4s
  ldr d20, [x9, #496]
  sqrdmulh v8.4s, v26.4s, v1.s[1]
  sub v31.4s, v3.4s, v31.4s
  mls v27.4s, v24.4s, v0.4s
  add v6.4s, v30.4s, v27.4s
  mul v24.4s, v26.4s, v1.s[0]
  ldp q1, q26, [x9, #32]
  add v23.4s, v18.4s, v29.4s
  add v3.4s, v4.4s, v2.4s
  sub v4.4s, v18.4s, v29.4s
  mul v29.4s, v23.4s, v20.s[0]
  mls v24.4s, v8.4s, v0.4s
  sqrdmulh v2.4s, v7.4s, v26.4s
  trn1 v26.2d, v16.2d, v9.2d
  sub v16.4s, v30.4s, v27.4s
  trn2 v27.2d, v21.2d, v31.2d
  sqrdmulh v8.4s, v23.4s, v20.s[1]
  add v18.4s, v5.4s, v19.4s
  trn2 v20.2d, v6.2d, v16.2d
  mul v1.4s, v7.4s, v1.4s
  mls v1.4s, v2.4s, v0.4s
  sub v7.4s, v28.4s, v24.4s
  add x7, x7, #64
  sub v5.4s, v5.4s, v19.4s
  add v23.4s, v28.4s, v24.4s
  ldp q9, q30, [x9, #64]
  sqrdmulh v28.4s, v17.4s, v30.4s
  add v24.4s, v3.4s, v22.4s
  ldp q30, q19, [x9, #192]
  trn1 v2.2d, v21.2d, v31.2d
  sqrdmulh v21.4s, v27.4s, v19.4s
  mul v19.4s, v17.4s, v9.4s
  trn1 v31.2d, v6.2d, v16.2d
  trn2 v6.2d, v23.2d, v7.2d
  mul v17.4s, v27.4s, v30.4s
  mls v29.4s, v8.4s, v0.4s
  mls v17.4s, v21.4s, v0.4s
  sub v3.4s, v3.4s, v22.4s
  ldr d8, [x9, #504]
  trn2 v21.2d, v24.2d, v3.2d
  sqrdmulh v16.4s, v4.4s, v8.s[1]
  add v9.4s, v18.4s, v29.4s
  sub v29.4s, v18.4s, v29.4s
  mul v22.4s, v4.4s, v8.s[0]
  ldp q30, q18, [x9, #224]
  sub v4.4s, v25.4s, v1.4s
  mls v22.4s, v16.4s, v0.4s
  mls v19.4s, v28.4s, v0.4s
  add v16.4s, v25.4s, v1.4s
  ldp q25, q8, [x9, #352]
  sqrdmulh v8.4s, v21.4s, v8.4s
  trn1 v24.2d, v24.2d, v3.2d
  mul v3.4s, v20.4s, v30.4s
  sub v1.4s, v26.4s, v19.4s
  trn2 v27.4s, v16.4s, v4.4s
  sqrdmulh v28.4s, v20.4s, v18.4s
  trn1 v18.4s, v16.4s, v4.4s
  sub v16.4s, v5.4s, v22.4s
  add v22.4s, v5.4s, v22.4s
  mul v25.4s, v21.4s, v25.4s
  add v21.4s, v26.4s, v19.4s
  trn1 v30.2d, v23.2d, v7.2d
  ldp q7, q19, [x9, #384]
  trn2 v5.4s, v21.4s, v1.4s
  mul v7.4s, v6.4s, v7.4s
  sqrdmulh v19.4s, v6.4s, v19.4s
  add v26.4s, v2.4s, v17.4s
  mls v3.4s, v28.4s, v0.4s
  trn2 v4.2d, v9.2d, v29.2d
  sub v23.4s, v2.4s, v17.4s
  trn1 v21.4s, v21.4s, v1.4s
  mls v7.4s, v19.4s, v0.4s
  ldp q20, q19, [x9, #512]
  mul v28.4s, v4.4s, v20.4s
  trn1 v29.2d, v9.2d, v29.2d
  trn2 v9.4s, v26.4s, v23.4s
  mls v25.4s, v8.4s, v0.4s
  sub v8.4s, v31.4s, v3.4s
  ldp q20, q6, [x9, #96]
  sqrdmulh v1.4s, v4.4s, v19.4s
  trn2 v2.2d, v22.2d, v16.2d
  sqrdmulh v6.4s, v27.4s, v6.4s
  add v3.4s, v31.4s, v3.4s
  mul v31.4s, v27.4s, v20.4s
  mls v31.4s, v6.4s, v0.4s
  trn1 v23.4s, v26.4s, v23.4s
  ldp q26, q27, [x9, #128]
  sqrdmulh v27.4s, v5.4s, v27.4s
  trn1 v17.2d, v22.2d, v16.2d
  trn2 v20.4s, v3.4s, v8.4s
  trn1 v22.4s, v3.4s, v8.4s
  ldp q6, q4, [x9, #256]
  mul v3.4s, v9.4s, v6.4s
  ldp q8, q6, [x9, #544]
  sub v19.4s, v24.4s, v25.4s
  sqrdmulh v9.4s, v9.4s, v4.4s
  mls v28.4s, v1.4s, v0.4s
  add v24.4s, v24.4s, v25.4s
  trn2 v16.4s, v24.4s, v19.4s
  mul v25.4s, v5.4s, v26.4s
  mls v25.4s, v27.4s, v0.4s
  add v26.4s, v30.4s, v7.4s
  sub v1.4s, v30.4s, v7.4s
  trn2 v30.4s, v26.4s, v1.4s
  trn1 v5.4s, v24.4s, v19.4s
  mls v3.4s, v9.4s, v0.4s
  ldp q27, q24, [x9, #288]
  mul v27.4s, v20.4s, v27.4s
  add v19.4s, v29.4s, v28.4s
  mul v9.4s, v2.4s, v8.4s
  sqrdmulh v4.4s, v2.4s, v6.4s
  add v6.4s, v18.4s, v31.4s
  sub v29.4s, v29.4s, v28.4s
  sqrdmulh v28.4s, v20.4s, v24.4s
  sub v7.4s, v18.4s, v31.4s
  ldp q18, q24, [x9, #416]
  mls v9.4s, v4.4s, v0.4s
  trn1 v20.4s, v26.4s, v1.4s
  add v1.4s, v21.4s, v25.4s
  sqrdmulh v24.4s, v16.4s, v24.4s
  ldp q4, q2, [x9, #448]
  sqrdmulh v8.4s, v30.4s, v2.4s
  st2 {v6.4s, v7.4s}, [x6], #32
  sub v2.4s, v21.4s, v25.4s
  mls v27.4s, v28.4s, v0.4s
  trn2 v31.4s, v19.4s, v29.4s
  trn1 v26.4s, v19.4s, v29.4s
  add v29.4s, v23.4s, v3.4s
  mul v7.4s, v30.4s, v4.4s
  add v4.4s, v17.4s, v9.4s
  sub v25.4s, v17.4s, v9.4s
  sub v30.4s, v23.4s, v3.4s
  trn2 v9.4s, v4.4s, v25.4s
  mls v7.4s, v8.4s, v0.4s
  ldp q21, q6, [x9, #608]
  mul v23.4s, v9.4s, v21.4s
  sub v8.4s, v20.4s, v7.4s
  ldp q17, q28, [x9, #576]
  sqrdmulh v28.4s, v31.4s, v28.4s
  st2 {v1.4s, v2.4s}, [x6], #32
  add v21.4s, v22.4s, v27.4s
  sqrdmulh v3.4s, v9.4s, v6.4s
  st2 {v29.4s, v30.4s}, [x6], #32
  sub v22.4s, v22.4s, v27.4s
  trn1 v2.4s, v4.4s, v25.4s
  st2 {v21.4s, v22.4s}, [x6], #32
  mls v23.4s, v3.4s, v0.4s
  mul v4.4s, v31.4s, v17.4s
  mul v9.4s, v16.4s, v18.4s
  sub v27.4s, v2.4s, v23.4s
  mls v9.4s, v24.4s, v0.4s
  add v18.4s, v5.4s, v9.4s
  mls v4.4s, v28.4s, v0.4s
  add x9, x9, #640
  sub v19.4s, v5.4s, v9.4s
  add v3.4s, v26.4s, v4.4s
  sub v4.4s, v26.4s, v4.4s
  st2 {v18.4s, v19.4s}, [x6], #32
  add v7.4s, v20.4s, v7.4s
  st2 {v7.4s, v8.4s}, [x6], #32
  add v26.4s, v2.4s, v23.4s
  st2 {v3.4s, v4.4s}, [x6], #32
  st2 {v26.4s, v27.4s}, [x6], #32
  subs x10, x10, #1
  b.ne Lfastpq_dsa_forward_tail_wide_loop1
  ret
FASTP_END fastpq_dsa_forward_tail_wide

FASTP_TEXT fastpq_dsa_row_head_wide
/* The layers on b0..b3, from x7 to x6 + 256 (b4, b5) + 64 (b2, b3) + 16 (b6, b7). Four doublings leave them below 15.2 q. */
  .p2align 6
FASTP_STATIC fastpq_dsa_row_head_wide
  FASTP_ADR x8, Ldsa_wide_cyclic
  ldp q2, q3, [x8, #32]
  movz x9, #4
  ldp q0, q1, [x8]
  .p2align 4
Lfastpq_dsa_row_head_wide_loop1:
  ldp q6, q16, [x7, #608]
  ldp q7, q30, [x7, #32]
  ldp q4, q5, [x7, #96]
  trn1 v8.4s, v5.4s, v16.4s
  ldp q20, q17, [x7, #544]
  trn2 v11.4s, v7.4s, v20.4s
  trn2 v5.4s, v5.4s, v16.4s
  sub v31.4s, v8.4s, v5.4s
  sqrdmulh v23.4s, v31.4s, v0.s[3]
  add v16.4s, v8.4s, v5.4s
  ldp q9, q28, [x7, #64]
  trn2 v29.4s, v30.4s, v17.4s
  trn1 v26.4s, v30.4s, v17.4s
  trn1 v17.4s, v7.4s, v20.4s
  ldp q27, q25, [x7, #512]
  ldp q8, q30, [x7]
  ldp q19, q22, [x7, #576]
  trn2 v18.4s, v28.4s, v22.4s
  trn1 v21.4s, v4.4s, v6.4s
  trn2 v10.4s, v4.4s, v6.4s
  sub v24.4s, v21.4s, v10.4s
  mul v4.4s, v31.4s, v0.s[2]
  add v5.4s, v21.4s, v10.4s
  sub v20.4s, v26.4s, v29.4s
  add x7, x7, #128
  trn1 v10.4s, v30.4s, v25.4s
  add v7.4s, v26.4s, v29.4s
  add v31.4s, v17.4s, v11.4s
  trn1 v26.4s, v28.4s, v22.4s
  sub v22.4s, v26.4s, v18.4s
  mls v4.4s, v23.4s, v0.s[0]
  trn2 v6.4s, v30.4s, v25.4s
  trn2 v28.4s, v8.4s, v27.4s
  trn1 v8.4s, v8.4s, v27.4s
  add v21.4s, v26.4s, v18.4s
  sub v29.4s, v17.4s, v11.4s
  trn2 v30.4s, v9.4s, v19.4s
  trn1 v25.4s, v9.4s, v19.4s
  add v9.4s, v10.4s, v6.4s
  sub v19.4s, v10.4s, v6.4s
  sub v27.4s, v5.4s, v16.4s
  sqrdmulh v17.4s, v20.4s, v0.s[3]
  sub v26.4s, v31.4s, v7.4s
  mul v20.4s, v20.4s, v0.s[2]
  add v11.4s, v24.4s, v4.4s
  sqrdmulh v23.4s, v27.4s, v0.s[3]
  sub v24.4s, v24.4s, v4.4s
  sub v4.4s, v25.4s, v30.4s
  add v6.4s, v5.4s, v16.4s
  add v5.4s, v31.4s, v7.4s
  mul v18.4s, v22.4s, v0.s[2]
  sqrdmulh v7.4s, v22.4s, v0.s[3]
  add v16.4s, v25.4s, v30.4s
  sub v30.4s, v16.4s, v21.4s
  mls v18.4s, v7.4s, v0.s[0]
  mls v20.4s, v17.4s, v0.s[0]
  add v17.4s, v16.4s, v21.4s
  add v7.4s, v8.4s, v28.4s
  sqrdmulh v25.4s, v19.4s, v0.s[3]
  mul v31.4s, v26.4s, v0.s[2]
  add v21.4s, v29.4s, v20.4s
  mul v10.4s, v19.4s, v0.s[2]
  mls v10.4s, v25.4s, v0.s[0]
  add v22.4s, v7.4s, v9.4s
  sqrdmulh v26.4s, v26.4s, v0.s[3]
  sqrdmulh v16.4s, v11.4s, v1.s[1]
  sub v25.4s, v8.4s, v28.4s
  sub v19.4s, v29.4s, v20.4s
  mls v31.4s, v26.4s, v0.s[0]
  sub v8.4s, v17.4s, v6.4s
  mul v28.4s, v27.4s, v0.s[2]
  mls v28.4s, v23.4s, v0.s[0]
  mul v20.4s, v11.4s, v1.s[0]
  sub v7.4s, v7.4s, v9.4s
  mls v20.4s, v16.4s, v0.s[0]
  sub v27.4s, v22.4s, v5.4s
  add v16.4s, v17.4s, v6.4s
  sqrdmulh v17.4s, v19.4s, v1.s[3]
  add v5.4s, v22.4s, v5.4s
  sqrdmulh v9.4s, v24.4s, v1.s[3]
  add v11.4s, v30.4s, v28.4s
  sqrdmulh v6.4s, v21.4s, v1.s[1]
  mul v24.4s, v24.4s, v1.s[2]
  mul v26.4s, v19.4s, v1.s[2]
  sub v19.4s, v4.4s, v18.4s
  mls v26.4s, v17.4s, v0.s[0]
  add v29.4s, v4.4s, v18.4s
  sub v4.4s, v30.4s, v28.4s
  mls v24.4s, v9.4s, v0.s[0]
  mul v9.4s, v8.4s, v0.s[2]
  add v17.4s, v25.4s, v10.4s
  sub v23.4s, v25.4s, v10.4s
  sqrdmulh v10.4s, v8.4s, v0.s[3]
  mul v28.4s, v21.4s, v1.s[0]
  add v18.4s, v29.4s, v20.4s
  sub v22.4s, v19.4s, v24.4s
  sqrdmulh v8.4s, v18.4s, v2.s[1]
  add v19.4s, v19.4s, v24.4s
  mul v24.4s, v18.4s, v2.s[0]
  mls v24.4s, v8.4s, v0.s[0]
  mls v28.4s, v6.4s, v0.s[0]
  sub v29.4s, v29.4s, v20.4s
  mls v9.4s, v10.4s, v0.s[0]
  sub v20.4s, v23.4s, v26.4s
  sqrdmulh v21.4s, v11.4s, v1.s[1]
  mul v18.4s, v29.4s, v3.s[0]
  sqrdmulh v6.4s, v29.4s, v3.s[1]
  mls v18.4s, v6.4s, v0.s[0]
  add v6.4s, v7.4s, v31.4s
  sub v31.4s, v7.4s, v31.4s
  sub v8.4s, v17.4s, v28.4s
  sqrdmulh v30.4s, v4.4s, v1.s[3]
  mul v25.4s, v4.4s, v1.s[2]
  add v29.4s, v17.4s, v28.4s
  add v28.4s, v23.4s, v26.4s
  sqrdmulh v23.4s, v22.4s, v3.s[3]
  mul v4.4s, v19.4s, v2.s[2]
  mul v26.4s, v11.4s, v1.s[0]
  add v11.4s, v27.4s, v9.4s
  sub v17.4s, v5.4s, v16.4s
  mul v7.4s, v22.4s, v3.s[2]
  sqrdmulh v10.4s, v19.4s, v2.s[3]
  mls v4.4s, v10.4s, v0.s[0]
  add v22.4s, v28.4s, v4.4s
  mls v26.4s, v21.4s, v0.s[0]
  add v21.4s, v29.4s, v24.4s
  mls v25.4s, v30.4s, v0.s[0]
  add v19.4s, v5.4s, v16.4s
  add v10.4s, v8.4s, v18.4s
  mls v7.4s, v23.4s, v0.s[0]
  sub v30.4s, v27.4s, v9.4s
  trn1 v9.4s, v19.4s, v21.4s
  sub v18.4s, v8.4s, v18.4s
  trn2 v8.4s, v19.4s, v21.4s
  sub v23.4s, v29.4s, v24.4s
  sub v4.4s, v28.4s, v4.4s
  add v28.4s, v6.4s, v26.4s
  add v24.4s, v31.4s, v25.4s
  sub v29.4s, v31.4s, v25.4s
  sub v19.4s, v6.4s, v26.4s
  trn2 v16.4s, v19.4s, v4.4s
  trn1 v26.4s, v17.4s, v23.4s
  trn1 v19.4s, v19.4s, v4.4s
  sub v21.4s, v20.4s, v7.4s
  trn1 v5.4s, v28.4s, v22.4s
  trn1 v27.2d, v9.2d, v5.2d
  trn2 v25.4s, v28.4s, v22.4s
  trn1 v31.2d, v8.2d, v25.2d
  stp q27, q31, [x6]
  add v28.4s, v20.4s, v7.4s
  trn1 v7.4s, v30.4s, v18.4s
  trn2 v27.4s, v24.4s, v28.4s
  trn1 v4.4s, v11.4s, v10.4s
  trn2 v6.4s, v29.4s, v21.4s
  trn2 v20.4s, v17.4s, v23.4s
  trn1 v31.4s, v29.4s, v21.4s
  trn2 v23.4s, v30.4s, v18.4s
  trn2 v17.2d, v26.2d, v19.2d
  trn2 v8.2d, v8.2d, v25.2d
  trn2 v22.4s, v11.4s, v10.4s
  trn1 v28.4s, v24.4s, v28.4s
  trn1 v10.2d, v26.2d, v19.2d
  trn1 v26.2d, v23.2d, v6.2d
  trn2 v24.2d, v9.2d, v5.2d
  stp q24, q8, [x6, #32]
  trn2 v8.2d, v4.2d, v28.2d
  trn2 v19.2d, v23.2d, v6.2d
  trn1 v6.2d, v7.2d, v31.2d
  trn1 v11.2d, v4.2d, v28.2d
  trn2 v29.2d, v20.2d, v16.2d
  trn2 v9.2d, v22.2d, v27.2d
  stp q6, q26, [x6, #192]
  stp q8, q9, [x6, #96]
  trn1 v25.2d, v22.2d, v27.2d
  trn2 v23.2d, v7.2d, v31.2d
  trn1 v5.2d, v20.2d, v16.2d
  stp q10, q5, [x6, #128]
  stp q23, q19, [x6, #224]
  stp q11, q25, [x6, #64]
  stp q17, q29, [x6, #160]
  add x6, x6, #256
  subs x9, x9, #1
  b.ne Lfastpq_dsa_row_head_wide_loop1
  ret
FASTP_END fastpq_dsa_row_head_wide

FASTP_TEXT fastpq_dsa_row_tail_wide
/* The layers on b4..b7 and the twist, from x7 to x6 + 256 (b2, b3) + 16 (b4..b7). The results are bounded by 0.54 q in absolute value. */
  .p2align 6
FASTP_STATIC fastpq_dsa_row_tail_wide
  movz w8, #57345
  movz x10, #4
  FASTP_ADR x9, Ldsa_wide_twist
  movk w8, #127, lsl #16
  dup v0.4s, w8
  .p2align 4
Lfastpq_dsa_row_tail_wide_loop1:
  ldp q22, q25, [x7, #768]
  ldp q17, q26, [x7, #800]
  ldp q30, q19, [x9]
  sqrdmulh v8.4s, v26.4s, v19.4s
  mul v12.4s, v26.4s, v30.4s
  ldp q27, q6, [x7, #288]
  sqrdmulh v26.4s, v27.4s, v19.4s
  sqrdmulh v28.4s, v6.4s, v19.4s
  ldp q18, q16, [x7, #544]
  sqrdmulh v29.4s, v25.4s, v19.4s
  ldp q1, q31, [x7, #512]
  ldp q5, q23, [x7, #256]
  sqrdmulh v9.4s, v5.4s, v19.4s
  mls v12.4s, v8.4s, v0.4s
  add v8.4s, v16.4s, v12.4s
  sub v16.4s, v16.4s, v12.4s
  sqrdmulh v10.4s, v17.4s, v19.4s
  mul v2.4s, v25.4s, v30.4s
  mls v2.4s, v29.4s, v0.4s
  mul v11.4s, v17.4s, v30.4s
  sqrdmulh v7.4s, v23.4s, v19.4s
  sub v4.4s, v31.4s, v2.4s
  ldp q20, q21, [x9, #32]
  sqrdmulh v25.4s, v8.4s, v21.4s
  sqrdmulh v29.4s, v22.4s, v19.4s
  mul v6.4s, v6.4s, v30.4s
  add v24.4s, v31.4s, v2.4s
  mul v2.4s, v22.4s, v30.4s
  mls v2.4s, v29.4s, v0.4s
  mul v31.4s, v23.4s, v30.4s
  sub v19.4s, v1.4s, v2.4s
  add v22.4s, v1.4s, v2.4s
  mul v29.4s, v8.4s, v20.4s
  mls v31.4s, v7.4s, v0.4s
  mul v8.4s, v27.4s, v30.4s
  mul v12.4s, v5.4s, v30.4s
  mls v6.4s, v28.4s, v0.4s
  mul v17.4s, v24.4s, v20.4s
  ldp q5, q30, [x9, #64]
  sqrdmulh v28.4s, v4.4s, v30.4s
  mls v12.4s, v9.4s, v0.4s
  ldp q7, q9, [x7]
  mls v29.4s, v25.4s, v0.4s
  mul v27.4s, v16.4s, v5.4s
  mls v11.4s, v10.4s, v0.4s
  sqrdmulh v2.4s, v24.4s, v21.4s
  sqrdmulh v24.4s, v16.4s, v30.4s
  mls v27.4s, v24.4s, v0.4s
  sub v25.4s, v18.4s, v11.4s
  mls v17.4s, v2.4s, v0.4s
  sub v3.4s, v7.4s, v12.4s
  add v23.4s, v18.4s, v11.4s
  sqrdmulh v24.4s, v22.4s, v21.4s
  add v11.4s, v7.4s, v12.4s
  ldp q18, q1, [x7, #32]
  mul v10.4s, v22.4s, v20.4s
  ldp q16, q7, [x9, #96]
  mls v8.4s, v26.4s, v0.4s
  mul v2.4s, v23.4s, v20.4s
  mls v10.4s, v24.4s, v0.4s
  sqrdmulh v20.4s, v19.4s, v30.4s
  sqrdmulh v12.4s, v25.4s, v30.4s
  add v30.4s, v1.4s, v6.4s
  sqrdmulh v21.4s, v23.4s, v21.4s
  add v24.4s, v9.4s, v31.4s
  add v26.4s, v30.4s, v29.4s
  mul v23.4s, v4.4s, v5.4s
  sub v4.4s, v1.4s, v6.4s
  add v6.4s, v18.4s, v8.4s
  mul v22.4s, v19.4s, v5.4s
  mul v5.4s, v25.4s, v5.4s
  mls v22.4s, v20.4s, v0.4s
  sub v1.4s, v18.4s, v8.4s
  mls v23.4s, v28.4s, v0.4s
  sub v25.4s, v24.4s, v17.4s
  add v8.4s, v24.4s, v17.4s
  sqrdmulh v24.4s, v26.4s, v7.4s
  mls v2.4s, v21.4s, v0.4s
  sub v28.4s, v9.4s, v31.4s
  mul v31.4s, v26.4s, v16.4s
  sqrdmulh v19.4s, v8.4s, v7.4s
  ldp q26, q20, [x9, #160]
  mls v31.4s, v24.4s, v0.4s
  add v7.4s, v4.4s, v27.4s
  sub v9.4s, v30.4s, v29.4s
  sqrdmulh v30.4s, v25.4s, v20.4s
  mul v21.4s, v25.4s, v26.4s
  add v25.4s, v6.4s, v2.4s
  mul v17.4s, v8.4s, v16.4s
  sub v27.4s, v4.4s, v27.4s
  mls v5.4s, v12.4s, v0.4s
  sqrdmulh v12.4s, v9.4s, v20.4s
  ldp q20, q18, [x9, #128]
  sub v24.4s, v28.4s, v23.4s
  mls v17.4s, v19.4s, v0.4s
  add v29.4s, v28.4s, v23.4s
  mul v16.4s, v29.4s, v20.4s
  sub v23.4s, v1.4s, v5.4s
  add v5.4s, v1.4s, v5.4s
  sub v6.4s, v6.4s, v2.4s
  sqrdmulh v2.4s, v7.4s, v18.4s
  mul v1.4s, v9.4s, v26.4s
  sub v4.4s, v3.4s, v22.4s
  mul v28.4s, v7.4s, v20.4s
  add v20.4s, v25.4s, v31.4s
  mls v28.4s, v2.4s, v0.4s
  add v2.4s, v5.4s, v28.4s
  mls v21.4s, v30.4s, v0.4s
  mls v1.4s, v12.4s, v0.4s
  ldp q9, q19, [x9, #192]
  sqrdmulh v29.4s, v29.4s, v18.4s
  sqrdmulh v30.4s, v27.4s, v19.4s
  sub v7.4s, v25.4s, v31.4s
  add v12.4s, v3.4s, v22.4s
  ldp q22, q26, [x9, #224]
  sqrdmulh v18.4s, v20.4s, v26.4s
  mul v31.4s, v20.4s, v22.4s
  mul v8.4s, v27.4s, v9.4s
  mls v8.4s, v30.4s, v0.4s
  sub v20.4s, v5.4s, v28.4s
  ldp q22, q28, [x9, #352]
  mul v5.4s, v24.4s, v9.4s
  add v9.4s, v6.4s, v1.4s
  mul v27.4s, v7.4s, v22.4s
  sub v26.4s, v11.4s, v10.4s
  mls v16.4s, v29.4s, v0.4s
  add v29.4s, v11.4s, v10.4s
  sqrdmulh v22.4s, v24.4s, v19.4s
  mls v5.4s, v22.4s, v0.4s
  add v22.4s, v4.4s, v5.4s
  ldp q25, q3, [x9, #256]
  sqrdmulh v11.4s, v7.4s, v28.4s
  sub v5.4s, v4.4s, v5.4s
  sqrdmulh v19.4s, v2.4s, v3.4s
  add v4.4s, v23.4s, v8.4s
  ldp q30, q10, [x9, #288]
  mul v24.4s, v9.4s, v30.4s
  sub v30.4s, v23.4s, v8.4s
  add v8.4s, v12.4s, v16.4s
  mul v7.4s, v2.4s, v25.4s
  sqrdmulh v10.4s, v9.4s, v10.4s
  ldp q9, q25, [x9, #320]
  sub v28.4s, v12.4s, v16.4s
  sub v2.4s, v6.4s, v1.4s
  mls v24.4s, v10.4s, v0.4s
  mls v31.4s, v18.4s, v0.4s
  mls v7.4s, v19.4s, v0.4s
  ldp q3, q6, [x9, #416]
  add v18.4s, v8.4s, v7.4s
  sub v16.4s, v8.4s, v7.4s
  mls v27.4s, v11.4s, v0.4s
  ldp q19, q10, [x9, #384]
  sqrdmulh v23.4s, v20.4s, v10.4s
  ldp q8, q12, [x9, #768]
  sub v10.4s, v29.4s, v17.4s
  sqrdmulh v11.4s, v16.4s, v12.4s
  sub v1.4s, v26.4s, v21.4s
  add v21.4s, v26.4s, v21.4s
  mul v26.4s, v16.4s, v8.4s
  sqrdmulh v7.4s, v2.4s, v6.4s
  sqrdmulh v6.4s, v4.4s, v25.4s
  add v12.4s, v29.4s, v17.4s
  sub v17.4s, v12.4s, v31.4s
  mul v16.4s, v20.4s, v19.4s
  ldp q20, q29, [x9, #736]
  ldp q19, q8, [x9, #512]
  sqrdmulh v25.4s, v18.4s, v8.4s
  mul v2.4s, v2.4s, v3.4s
  mul v9.4s, v4.4s, v9.4s
  mul v4.4s, v18.4s, v19.4s
  mls v26.4s, v11.4s, v0.4s
  mls v2.4s, v7.4s, v0.4s
  add v8.4s, v12.4s, v31.4s
  sub v12.4s, v10.4s, v27.4s
  mls v16.4s, v23.4s, v0.4s
  sub v7.4s, v21.4s, v24.4s
  add v31.4s, v21.4s, v24.4s
  mls v4.4s, v25.4s, v0.4s
  ldp q25, q19, [x9, #864]
  ldp q24, q23, [x9, #544]
  sqrdmulh v3.4s, v17.4s, v29.4s
  mul v17.4s, v17.4s, v20.4s
  add v11.4s, v10.4s, v27.4s
  mls v9.4s, v6.4s, v0.4s
  sub v29.4s, v22.4s, v9.4s
  mul v24.4s, v31.4s, v24.4s
  add v21.4s, v22.4s, v9.4s
  sqrdmulh v18.4s, v31.4s, v23.4s
  ldp q6, q31, [x9, #480]
  mls v17.4s, v3.4s, v0.4s
  ldp q3, q27, [x9, #448]
  stp q17, q26, [x6, #128]
  add v9.4s, v1.4s, v2.4s
  sub v2.4s, v1.4s, v2.4s
  ldp q26, q23, [x9, #800]
  sqrdmulh v17.4s, v30.4s, v27.4s
  ldp q20, q22, [x9, #576]
  mul v27.4s, v7.4s, v26.4s
  sqrdmulh v31.4s, v8.4s, v31.4s
  mls v24.4s, v18.4s, v0.4s
  mul v8.4s, v8.4s, v6.4s
  mul v18.4s, v30.4s, v3.4s
  sqrdmulh v22.4s, v21.4s, v22.4s
  mul v20.4s, v21.4s, v20.4s
  sqrdmulh v21.4s, v7.4s, v23.4s
  mls v8.4s, v31.4s, v0.4s
  stp q8, q4, [x6]
  ldp q26, q10, [x9, #640]
  add v6.4s, v28.4s, v16.4s
  sqrdmulh v1.4s, v6.4s, v10.4s
  mul v10.4s, v12.4s, v25.4s
  sub v25.4s, v28.4s, v16.4s
  mul v26.4s, v6.4s, v26.4s
  mls v18.4s, v17.4s, v0.4s
  ldp q23, q8, [x9, #960]
  ldp q31, q17, [x9, #928]
  ldp q6, q30, [x9, #608]
  ldp q16, q3, [x9, #832]
  sub v4.4s, v5.4s, v18.4s
  sqrdmulh v7.4s, v12.4s, v19.4s
  mul v19.4s, v29.4s, v16.4s
  mls v20.4s, v22.4s, v0.4s
  stp q24, q20, [x6, #32]
  sqrdmulh v24.4s, v11.4s, v30.4s
  ldp q20, q28, [x9, #896]
  add v30.4s, v5.4s, v18.4s
  ldp q12, q22, [x9, #704]
  sqrdmulh v5.4s, v2.4s, v17.4s
  sqrdmulh v18.4s, v25.4s, v28.4s
  mul v16.4s, v11.4s, v6.4s
  mul v6.4s, v30.4s, v12.4s
  sqrdmulh v30.4s, v30.4s, v22.4s
  sqrdmulh v29.4s, v29.4s, v3.4s
  sqrdmulh v22.4s, v4.4s, v8.4s
  mls v19.4s, v29.4s, v0.4s
  mls v27.4s, v21.4s, v0.4s
  mul v21.4s, v25.4s, v20.4s
  ldp q11, q12, [x9, #672]
  mls v26.4s, v1.4s, v0.4s
  mul v17.4s, v9.4s, v11.4s
  mul v1.4s, v4.4s, v23.4s
  mul v23.4s, v2.4s, v31.4s
  mls v21.4s, v18.4s, v0.4s
  sqrdmulh v12.4s, v9.4s, v12.4s
  mls v16.4s, v24.4s, v0.4s
  mls v10.4s, v7.4s, v0.4s
  stp q10, q21, [x6, #192]
  stp q16, q26, [x6, #64]
  mls v6.4s, v30.4s, v0.4s
  add x7, x7, #64
  mls v17.4s, v12.4s, v0.4s
  stp q17, q6, [x6, #96]
  stp q27, q19, [x6, #160]
  mls v1.4s, v22.4s, v0.4s
  mls v23.4s, v5.4s, v0.4s
  add x9, x9, #992
  stp q23, q1, [x6, #224]
  add x6, x6, #256
  subs x10, x10, #1
  b.ne Lfastpq_dsa_row_tail_wide_loop1
  ret
FASTP_END fastpq_dsa_row_tail_wide

FASTP_TEXT fastpq_dsa_products4_wide
/* The sum of 4 products of the polynomials from x7 and x8 on, the last being at x9 and x10, to x6 + 64 (b3..b6) + 32 b2 +
 * 16 b1 with lanes (b0, b7). Sums are below 2^52 and their remainders below 0.95 q. */
  .p2align 6
FASTP_STATIC fastpq_dsa_products4_wide
  FASTP_ADR x11, Ldsa_wide_barrett
  add x8, x8, #1024
  ldr q0, [x11]
  add x7, x7, #1024
  add x13, x7, #2048
  add x14, x8, #2048
  movz x12, #16
  .p2align 4
Lfastpq_dsa_products4_wide_loop1:
  ldp q27, q8, [x8, #-1024]
  ldp q16, q3, [x7, #-1024]
  smull2 v22.2d, v3.4s, v8.4s
  smull2 v6.2d, v16.4s, v27.4s
  ldp q25, q21, [x8, #-512]
  smull v5.2d, v16.2s, v27.2s
  ldp q16, q2, [x7, #-512]
  smull v23.2d, v2.2s, v21.2s
  smull v1.2d, v16.2s, v25.2s
  ldp q31, q18, [x8]
  ldp q28, q30, [x7]
  smull2 v24.2d, v2.4s, v21.4s
  smlal v5.2d, v28.2s, v31.2s
  ldp q7, q20, [x9]
  ldp q10, q2, [x8, #512]
  ldp q17, q9, [x7, #512]
  smlal2 v24.2d, v9.4s, v2.4s
  smull2 v26.2d, v16.4s, v25.4s
  ldp q19, q4, [x14, #-1024]
  ldp q27, q29, [x13, #-1024]
  add x7, x7, #32
  smull v21.2d, v3.2s, v8.2s
  smlal2 v22.2d, v30.4s, v18.4s
  smlal2 v6.2d, v28.4s, v31.4s
  smlal2 v22.2d, v29.4s, v4.4s
  smlal2 v26.2d, v17.4s, v10.4s
  smlal v21.2d, v30.2s, v18.2s
  ldp q28, q16, [x14, #-512]
  add x14, x14, #32
  smlal v23.2d, v9.2s, v2.2s
  ldp q25, q9, [x13, #-512]
  smlal v23.2d, v9.2s, v16.2s
  smlal v5.2d, v27.2s, v19.2s
  smlal2 v6.2d, v27.4s, v19.4s
  smlal v1.2d, v17.2s, v10.2s
  ldp q18, q10, [x10]
  add x13, x13, #32
  smlal v21.2d, v29.2s, v4.2s
  smlal2 v24.2d, v9.4s, v16.4s
  smlal2 v26.2d, v25.4s, v28.4s
  smlal2 v22.2d, v20.4s, v10.4s
  rshrn v8.2s, v22.2d, #22
  ldp q17, q2, [x10, #512]
  smlal v1.2d, v25.2s, v28.2s
  ldp q16, q31, [x9, #512]
  smlal v21.2d, v20.2s, v10.2s
  add x9, x9, #32
  smlal2 v6.2d, v7.4s, v18.4s
  rshrn v10.2s, v21.2d, #22
  smlal v5.2d, v7.2s, v18.2s
  rshrn v28.2s, v5.2d, #22
  rshrn v18.2s, v6.2d, #22
  smlal v23.2d, v31.2s, v2.2s
  rshrn2 v10.4s, v23.2d, #22
  smlal2 v26.2d, v16.4s, v17.4s
  smlal v1.2d, v16.2s, v17.2s
  rshrn2 v18.4s, v26.2d, #22
  smlal2 v24.2d, v31.4s, v2.4s
  rshrn2 v28.4s, v1.2d, #22
  rshrn2 v8.4s, v24.2d, #22
  uzp1 v31.4s, v6.4s, v26.4s
  sqrdmulh v25.4s, v18.4s, v0.s[1]
  sqrdmulh v27.4s, v28.4s, v0.s[1]
  mls v31.4s, v25.4s, v0.s[0]
  uzp1 v6.4s, v5.4s, v1.4s
  sqrdmulh v3.4s, v8.4s, v0.s[1]
  uzp1 v30.4s, v21.4s, v23.4s
  sqrdmulh v17.4s, v10.4s, v0.s[1]
  uzp1 v10.4s, v22.4s, v24.4s
  mls v6.4s, v27.4s, v0.s[0]
  stp q6, q31, [x6], #32
  mls v30.4s, v17.4s, v0.s[0]
  mls v10.4s, v3.4s, v0.s[0]
  stp q30, q10, [x6], #32
  add x8, x8, #32
  add x10, x10, #32
  subs x12, x12, #1
  b.ne Lfastpq_dsa_products4_wide_loop1
  ret
FASTP_END fastpq_dsa_products4_wide

FASTP_TEXT fastpq_dsa_products5_wide
/* The sum of 5 products of the polynomials from x7 and x8 on, the last being at x9 and x10, to x6 + 64 (b3..b6) + 32 b2 +
 * 16 b1 with lanes (b0, b7). Sums are below 2^52 and their remainders below 0.95 q. */
  .p2align 6
FASTP_STATIC fastpq_dsa_products5_wide
  add x8, x8, #1024
  add x14, x8, #2048
  add x7, x7, #1024
  FASTP_ADR x11, Ldsa_wide_barrett
  movz x12, #16
  add x13, x7, #2048
  ldr q0, [x11]
  .p2align 4
Lfastpq_dsa_products5_wide_loop1:
  ldp q2, q24, [x7, #-512]
  ldp q27, q4, [x8, #-512]
  ldp q6, q5, [x7, #-1024]
  smull2 v20.2d, v2.4s, v27.4s
  smull v19.2d, v2.2s, v27.2s
  smull2 v26.2d, v24.4s, v4.4s
  ldp q9, q2, [x8, #-1024]
  smull v17.2d, v5.2s, v2.2s
  ldp q30, q10, [x7, #512]
  ldp q21, q27, [x8, #512]
  smull v31.2d, v6.2s, v9.2s
  smull2 v22.2d, v5.4s, v2.4s
  ldp q7, q28, [x7]
  smull2 v6.2d, v6.4s, v9.4s
  ldp q29, q3, [x13, #-1024]
  smull v23.2d, v24.2s, v4.2s
  ldp q25, q4, [x8]
  smlal v31.2d, v7.2s, v25.2s
  smlal2 v20.2d, v30.4s, v21.4s
  smlal v17.2d, v28.2s, v4.2s
  smlal2 v22.2d, v28.4s, v4.4s
  ldp q8, q9, [x14, #-1024]
  ldp q24, q16, [x9]
  smlal v19.2d, v30.2s, v21.2s
  smlal v23.2d, v10.2s, v27.2s
  smlal2 v26.2d, v10.4s, v27.4s
  smlal v31.2d, v29.2s, v8.2s
  ldp q27, q4, [x14, #-512]
  ldp q18, q2, [x13, #-512]
  ldp q30, q5, [x14]
  ldp q10, q28, [x13]
  smlal2 v20.2d, v18.4s, v27.4s
  smlal2 v6.2d, v7.4s, v25.4s
  smlal2 v6.2d, v29.4s, v8.4s
  smlal v31.2d, v10.2s, v30.2s
  smlal2 v22.2d, v3.4s, v9.4s
  smlal v23.2d, v2.2s, v4.2s
  smlal v19.2d, v18.2s, v27.2s
  smlal v17.2d, v3.2s, v9.2s
  smlal v17.2d, v28.2s, v5.2s
  smlal2 v6.2d, v10.4s, v30.4s
  ldp q29, q7, [x10]
  smlal v31.2d, v24.2s, v29.2s
  smlal2 v6.2d, v24.4s, v29.4s
  ldp q30, q24, [x10, #512]
  smlal2 v22.2d, v28.4s, v5.4s
  ldp q29, q9, [x14, #512]
  smlal2 v22.2d, v16.4s, v7.4s
  add x8, x8, #32
  rshrn v3.2s, v22.2d, #22
  smlal2 v26.2d, v2.4s, v4.4s
  add x10, x10, #32
  rshrn v25.2s, v6.2d, #22
  ldp q2, q5, [x13, #512]
  smlal v23.2d, v5.2s, v9.2s
  ldp q4, q1, [x9, #512]
  smlal2 v26.2d, v5.4s, v9.4s
  add x9, x9, #32
  smlal v17.2d, v16.2s, v7.2s
  smlal v19.2d, v2.2s, v29.2s
  rshrn v10.2s, v31.2d, #22
  rshrn v27.2s, v17.2d, #22
  smlal2 v26.2d, v1.4s, v24.4s
  smlal v19.2d, v4.2s, v30.2s
  rshrn2 v10.4s, v19.2d, #22
  smlal v23.2d, v1.2s, v24.2s
  rshrn2 v27.4s, v23.2d, #22
  add x14, x14, #32
  sqrdmulh v7.4s, v27.4s, v0.s[1]
  uzp1 v5.4s, v17.4s, v23.4s
  uzp1 v21.4s, v22.4s, v26.4s
  smlal2 v20.2d, v2.4s, v29.4s
  smlal2 v20.2d, v4.4s, v30.4s
  rshrn2 v25.4s, v20.2d, #22
  uzp1 v22.4s, v6.4s, v20.4s
  sqrdmulh v9.4s, v25.4s, v0.s[1]
  add x7, x7, #32
  rshrn2 v3.4s, v26.2d, #22
  sqrdmulh v4.4s, v3.4s, v0.s[1]
  mls v22.4s, v9.4s, v0.s[0]
  uzp1 v1.4s, v31.4s, v19.4s
  sqrdmulh v25.4s, v10.4s, v0.s[1]
  mls v1.4s, v25.4s, v0.s[0]
  stp q1, q22, [x6], #32
  mls v21.4s, v4.4s, v0.s[0]
  mls v5.4s, v7.4s, v0.s[0]
  stp q5, q21, [x6], #32
  add x13, x13, #32
  subs x12, x12, #1
  b.ne Lfastpq_dsa_products5_wide_loop1
  ret
FASTP_END fastpq_dsa_products5_wide

FASTP_TEXT fastpq_dsa_products6_wide
/* The sum of 6 products of the polynomials from x7 and x8 on, the last being at x9 and x10, to x6 + 64 (b3..b6) + 32 b2 +
 * 16 b1 with lanes (b0, b7). Sums are below 2^52 and their remainders below 0.95 q. */
  .p2align 6
FASTP_STATIC fastpq_dsa_products6_wide
  add x8, x8, #1024
  add x7, x7, #1024
  add x13, x7, #2048
  add x15, x13, #2048
  add x14, x8, #2048
  add x16, x14, #2048
  FASTP_ADR x12, Ldsa_wide_barrett
  ldr q0, [x12]
  movz x12, #16
  .p2align 4
Lfastpq_dsa_products6_wide_loop1:
  ldp q30, q3, [x7, #-1024]
  ldp q21, q31, [x8, #-1024]
  smull2 v6.2d, v30.4s, v21.4s
  smull v5.2d, v30.2s, v21.2s
  ldp q7, q9, [x8, #-512]
  ldp q2, q24, [x7, #-512]
  smull v23.2d, v24.2s, v9.2s
  smull2 v20.2d, v2.4s, v7.4s
  ldp q27, q4, [x14, #-1024]
  ldp q16, q26, [x7]
  ldp q8, q29, [x8]
  smlal2 v6.2d, v16.4s, v8.4s
  smull v21.2d, v3.2s, v31.2s
  ldp q18, q28, [x7, #512]
  smull v19.2d, v2.2s, v7.2s
  ldp q30, q7, [x13, #-1024]
  smull2 v22.2d, v3.4s, v31.4s
  ldp q10, q2, [x8, #512]
  smull2 v24.2d, v24.4s, v9.4s
  smlal v5.2d, v16.2s, v8.2s
  smlal2 v20.2d, v18.4s, v10.4s
  smlal v5.2d, v30.2s, v27.2s
  ldp q25, q3, [x14, #-512]
  ldp q31, q1, [x14]
  smlal v21.2d, v26.2s, v29.2s
  smlal v21.2d, v7.2s, v4.2s
  smlal2 v22.2d, v26.4s, v29.4s
  smlal2 v6.2d, v30.4s, v27.4s
  ldp q9, q30, [x13]
  smlal2 v24.2d, v28.4s, v2.4s
  add x7, x7, #32
  ldp q26, q8, [x13, #-512]
  smlal v19.2d, v18.2s, v10.2s
  ldp q27, q16, [x15, #-512]
  add x8, x8, #32
  smlal2 v24.2d, v8.4s, v3.4s
  smlal2 v20.2d, v26.4s, v25.4s
  smlal2 v22.2d, v7.4s, v4.4s
  smlal2 v6.2d, v9.4s, v31.4s
  smlal v23.2d, v28.2s, v2.2s
  smlal v5.2d, v9.2s, v31.2s
  ldp q17, q29, [x13, #512]
  ldp q28, q18, [x10, #512]
  smlal v23.2d, v8.2s, v3.2s
  smlal v19.2d, v26.2s, v25.2s
  ldp q7, q25, [x14, #512]
  ldp q8, q4, [x15, #-1024]
  smlal v21.2d, v30.2s, v1.2s
  ldp q3, q26, [x16, #-512]
  smlal2 v22.2d, v30.4s, v1.4s
  ldp q2, q31, [x16, #-1024]
  smlal2 v6.2d, v8.4s, v2.4s
  smlal v21.2d, v4.2s, v31.2s
  ldp q9, q10, [x10]
  smlal2 v24.2d, v29.4s, v25.4s
  smlal2 v20.2d, v17.4s, v7.4s
  smlal2 v20.2d, v27.4s, v3.4s
  smlal2 v22.2d, v4.4s, v31.4s
  smlal v23.2d, v29.2s, v25.2s
  ldp q30, q29, [x9, #512]
  smlal v5.2d, v8.2s, v2.2s
  add x15, x15, #32
  smlal v19.2d, v17.2s, v7.2s
  add x16, x16, #32
  smlal v19.2d, v27.2s, v3.2s
  add x14, x14, #32
  ldp q4, q8, [x9]
  smlal v21.2d, v8.2s, v10.2s
  smlal v5.2d, v4.2s, v9.2s
  rshrn v1.2s, v21.2d, #22
  rshrn v17.2s, v5.2d, #22
  add x13, x13, #32
  smlal v19.2d, v30.2s, v28.2s
  uzp1 v2.4s, v5.4s, v19.4s
  smlal2 v6.2d, v4.4s, v9.4s
  rshrn v31.2s, v6.2d, #22
  smlal v23.2d, v16.2s, v26.2s
  smlal2 v20.2d, v30.4s, v28.4s
  smlal v23.2d, v29.2s, v18.2s
  smlal2 v24.2d, v16.4s, v26.4s
  uzp1 v26.4s, v6.4s, v20.4s
  rshrn2 v17.4s, v19.2d, #22
  sqrdmulh v5.4s, v17.4s, v0.s[1]
  rshrn2 v31.4s, v20.2d, #22
  mls v2.4s, v5.4s, v0.s[0]
  smlal2 v22.2d, v8.4s, v10.4s
  rshrn v19.2s, v22.2d, #22
  smlal2 v24.2d, v29.4s, v18.4s
  rshrn2 v1.4s, v23.2d, #22
  sqrdmulh v7.4s, v1.4s, v0.s[1]
  sqrdmulh v17.4s, v31.4s, v0.s[1]
  rshrn2 v19.4s, v24.2d, #22
  uzp1 v22.4s, v22.4s, v24.4s
  sqrdmulh v18.4s, v19.4s, v0.s[1]
  uzp1 v27.4s, v21.4s, v23.4s
  mls v26.4s, v17.4s, v0.s[0]
  stp q2, q26, [x6], #32
  add x10, x10, #32
  mls v22.4s, v18.4s, v0.s[0]
  mls v27.4s, v7.4s, v0.s[0]
  stp q27, q22, [x6], #32
  add x9, x9, #32
  subs x12, x12, #1
  b.ne Lfastpq_dsa_products6_wide_loop1
  ret
FASTP_END fastpq_dsa_products6_wide

FASTP_TEXT fastpq_dsa_products7_wide
/* The sum of 7 products of the polynomials from x7 and x8 on, the last being at x9 and x10, to x6 + 64 (b3..b6) + 32 b2 +
 * 16 b1 with lanes (b0, b7). Sums are below 2^52 and their remainders below 0.95 q. */
  .p2align 6
FASTP_STATIC fastpq_dsa_products7_wide
  add x8, x8, #1024
  add x7, x7, #1024
  add x13, x7, #2048
  add x15, x13, #2048
  add x14, x8, #2048
  add x16, x14, #2048
  FASTP_ADR x12, Ldsa_wide_barrett
  ldr q0, [x12]
  movz x12, #16
  .p2align 4
Lfastpq_dsa_products7_wide_loop1:
  ldp q23, q29, [x8, #-1024]
  ldp q21, q26, [x7, #-1024]
  smull2 v6.2d, v21.4s, v23.4s
  smull v5.2d, v21.2s, v23.2s
  ldp q1, q25, [x8, #-512]
  ldp q2, q22, [x7, #-512]
  smull v23.2d, v22.2s, v25.2s
  smull v19.2d, v2.2s, v1.2s
  ldp q10, q16, [x14]
  ldp q27, q9, [x7, #512]
  ldp q31, q7, [x8, #512]
  smlal v19.2d, v27.2s, v31.2s
  smull v21.2d, v26.2s, v29.2s
  smull2 v24.2d, v22.4s, v25.4s
  smull2 v22.2d, v26.4s, v29.4s
  smlal2 v24.2d, v9.4s, v7.4s
  smlal v23.2d, v9.2s, v7.2s
  ldp q18, q26, [x7]
  smull2 v20.2d, v2.4s, v1.4s
  smlal2 v20.2d, v27.4s, v31.4s
  ldp q9, q1, [x8]
  ldp q4, q28, [x14, #512]
  smlal v21.2d, v26.2s, v1.2s
  smlal v5.2d, v18.2s, v9.2s
  add x8, x8, #32
  ldp q3, q7, [x13, #-512]
  ldp q25, q27, [x16, #-512]
  ldp q17, q8, [x14, #-512]
  ldp q29, q2, [x13, #-1024]
  smlal v19.2d, v3.2s, v17.2s
  smlal v23.2d, v7.2s, v8.2s
  ldp q30, q31, [x14, #-1024]
  smlal v5.2d, v29.2s, v30.2s
  smlal2 v6.2d, v18.4s, v9.4s
  smlal2 v24.2d, v7.4s, v8.4s
  smlal2 v22.2d, v26.4s, v1.4s
  smlal v21.2d, v2.2s, v31.2s
  smlal2 v22.2d, v2.4s, v31.4s
  ldp q31, q7, [x13]
  ldp q26, q8, [x13, #512]
  add x13, x13, #32
  smlal2 v22.2d, v7.4s, v16.4s
  smlal2 v20.2d, v3.4s, v17.4s
  ldp q9, q3, [x16, #512]
  smlal2 v20.2d, v26.4s, v4.4s
  add x14, x14, #32
  smlal2 v6.2d, v29.4s, v30.4s
  smlal2 v6.2d, v31.4s, v10.4s
  ldp q17, q1, [x15, #-1024]
  smlal v21.2d, v7.2s, v16.2s
  ldp q7, q2, [x16, #-1024]
  smlal v21.2d, v1.2s, v2.2s
  smlal v23.2d, v8.2s, v28.2s
  smlal v5.2d, v31.2s, v10.2s
  ldp q31, q10, [x15]
  add x7, x7, #32
  ldp q16, q29, [x16]
  smlal2 v22.2d, v1.4s, v2.4s
  smlal v5.2d, v17.2s, v7.2s
  smlal2 v6.2d, v17.4s, v7.4s
  smlal2 v6.2d, v31.4s, v16.4s
  ldp q18, q7, [x15, #-512]
  smlal v23.2d, v7.2s, v27.2s
  smlal v21.2d, v10.2s, v29.2s
  smlal2 v24.2d, v8.4s, v28.4s
  add x16, x16, #32
  smlal2 v20.2d, v18.4s, v25.4s
  ldp q17, q1, [x15, #512]
  smlal2 v20.2d, v17.4s, v9.4s
  smlal2 v24.2d, v7.4s, v27.4s
  smlal v19.2d, v26.2s, v4.2s
  smlal2 v24.2d, v1.4s, v3.4s
  smlal v19.2d, v18.2s, v25.2s
  smlal2 v22.2d, v10.4s, v29.4s
  ldp q4, q8, [x10]
  ldp q10, q28, [x9, #512]
  ldp q18, q7, [x9]
  smlal2 v6.2d, v18.4s, v4.4s
  ldp q29, q30, [x10, #512]
  smlal v23.2d, v1.2s, v3.2s
  smlal v21.2d, v7.2s, v8.2s
  rshrn v1.2s, v21.2d, #22
  smlal v23.2d, v28.2s, v30.2s
  rshrn2 v1.4s, v23.2d, #22
  smlal v19.2d, v17.2s, v9.2s
  rshrn v9.2s, v6.2d, #22
  smlal2 v20.2d, v10.4s, v29.4s
  rshrn2 v9.4s, v20.2d, #22
  sqrdmulh v27.4s, v9.4s, v0.s[1]
  uzp1 v25.4s, v21.4s, v23.4s
  smlal v19.2d, v10.2s, v29.2s
  smlal2 v22.2d, v7.4s, v8.4s
  rshrn v7.2s, v22.2d, #22
  smlal v5.2d, v31.2s, v16.2s
  smlal v5.2d, v18.2s, v4.2s
  add x10, x10, #32
  rshrn v18.2s, v5.2d, #22
  smlal2 v24.2d, v28.4s, v30.4s
  uzp1 v17.4s, v22.4s, v24.4s
  sqrdmulh v1.4s, v1.4s, v0.s[1]
  add x9, x9, #32
  rshrn2 v18.4s, v19.2d, #22
  sqrdmulh v29.4s, v18.4s, v0.s[1]
  rshrn2 v7.4s, v24.2d, #22
  uzp1 v4.4s, v6.4s, v20.4s
  mls v4.4s, v27.4s, v0.s[0]
  uzp1 v8.4s, v5.4s, v19.4s
  mls v8.4s, v29.4s, v0.s[0]
  stp q8, q4, [x6], #32
  sqrdmulh v18.4s, v7.4s, v0.s[1]
  add x15, x15, #32
  mls v17.4s, v18.4s, v0.s[0]
  mls v25.4s, v1.4s, v0.s[0]
  stp q25, q17, [x6], #32
  subs x12, x12, #1
  b.ne Lfastpq_dsa_products7_wide_loop1
  ret
FASTP_END fastpq_dsa_products7_wide

FASTP_TEXT fastpq_dsa_products8_wide
/* The sum of 8 products of the polynomials from x7 and x8 on, the last being at x9 and x10, to x6 + 64 (b3..b6) + 32 b2 +
 * 16 b1 with lanes (b0, b7). Sums are below 2^52 and their remainders below 0.95 q. */
  .p2align 6
FASTP_STATIC fastpq_dsa_products8_wide
  FASTP_ADR x16, Ldsa_wide_barrett
  add x7, x7, #1024
  add x13, x7, #2048
  ldr q0, [x16]
  add x15, x13, #2048
  add x8, x8, #1024
  add x14, x8, #2048
  movz x12, #16
  add x16, x14, #2048
  add x11, x16, #2048
  add x17, x15, #2048
  .p2align 4
Lfastpq_dsa_products8_wide_loop1:
  ldp q29, q3, [x8, #-1024]
  ldp q19, q24, [x7, #-1024]
  ldp q4, q8, [x8, #512]
  smull2 v22.2d, v24.4s, v3.4s
  smull v5.2d, v19.2s, v29.2s
  ldp q18, q31, [x7, #-512]
  smull v21.2d, v24.2s, v3.2s
  ldp q28, q2, [x8, #-512]
  smull2 v20.2d, v18.4s, v28.4s
  ldp q1, q17, [x7]
  smull v23.2d, v31.2s, v2.2s
  ldp q7, q16, [x13, #-512]
  smull2 v6.2d, v19.4s, v29.4s
  ldp q29, q27, [x7, #512]
  smlal v23.2d, v27.2s, v8.2s
  ldp q30, q26, [x8]
  smull v19.2d, v18.2s, v28.2s
  smlal2 v22.2d, v17.4s, v26.4s
  smlal v5.2d, v1.2s, v30.2s
  ldp q28, q25, [x13, #-1024]
  smull2 v24.2d, v31.4s, v2.4s
  smlal2 v24.2d, v27.4s, v8.4s
  ldp q31, q18, [x14, #-512]
  smlal2 v20.2d, v29.4s, v4.4s
  ldp q8, q3, [x14, #-1024]
  smlal2 v24.2d, v16.4s, v18.4s
  smlal v19.2d, v29.2s, v4.2s
  ldp q2, q29, [x13]
  smlal v21.2d, v17.2s, v26.2s
  ldp q17, q4, [x14]
  smlal2 v6.2d, v1.4s, v30.4s
  ldp q1, q26, [x16]
  ldp q30, q27, [x14, #512]
  smlal v23.2d, v16.2s, v18.2s
  smlal2 v20.2d, v7.4s, v31.4s
  smlal2 v6.2d, v28.4s, v8.4s
  smlal2 v6.2d, v2.4s, v17.4s
  smlal v5.2d, v28.2s, v8.2s
  smlal v21.2d, v25.2s, v3.2s
  smlal v19.2d, v7.2s, v31.2s
  smlal v5.2d, v2.2s, v17.2s
  ldp q7, q31, [x15, #-512]
  ldp q17, q8, [x13, #512]
  smlal v23.2d, v8.2s, v27.2s
  smlal2 v22.2d, v25.4s, v3.4s
  smlal2 v22.2d, v29.4s, v4.4s
  add x14, x14, #32
  smlal v19.2d, v17.2s, v30.2s
  ldp q2, q28, [x16, #-1024]
  add x7, x7, #32
  smlal v21.2d, v29.2s, v4.2s
  ldp q16, q25, [x15, #-1024]
  smlal v21.2d, v25.2s, v28.2s
  ldp q18, q29, [x15]
  smlal2 v6.2d, v16.4s, v2.4s
  smlal v21.2d, v29.2s, v26.2s
  smlal2 v22.2d, v25.4s, v28.4s
  smlal2 v22.2d, v29.4s, v26.4s
  ldp q28, q4, [x16, #-512]
  smlal2 v20.2d, v17.4s, v30.4s
  smlal v19.2d, v7.2s, v28.2s
  smlal2 v20.2d, v7.4s, v28.4s
  smlal2 v24.2d, v8.4s, v27.4s
  smlal2 v24.2d, v31.4s, v4.4s
  smlal v5.2d, v16.2s, v2.2s
  ldp q8, q26, [x16, #512]
  ldp q25, q2, [x11, #-1024]
  smlal v5.2d, v18.2s, v1.2s
  ldp q30, q3, [x9]
  add x16, x16, #32
  ldp q29, q28, [x15, #512]
  smlal2 v20.2d, v29.4s, v8.4s
  smlal v23.2d, v31.2s, v4.2s
  ldp q27, q31, [x11, #-512]
  add x11, x11, #32
  smlal2 v6.2d, v18.4s, v1.4s
  ldp q4, q1, [x10, #512]
  smlal v23.2d, v28.2s, v26.2s
  ldp q18, q7, [x17, #-1024]
  smlal2 v6.2d, v18.4s, v25.4s
  smlal v5.2d, v18.2s, v25.2s
  smlal2 v22.2d, v7.4s, v2.4s
  smlal v21.2d, v7.2s, v2.2s
  smlal2 v24.2d, v28.4s, v26.4s
  smlal v19.2d, v29.2s, v8.2s
  ldp q17, q16, [x17, #-512]
  smlal v19.2d, v17.2s, v27.2s
  add x8, x8, #32
  add x17, x17, #32
  ldp q8, q7, [x10]
  smlal2 v6.2d, v30.4s, v8.4s
  ldp q29, q25, [x9, #512]
  smlal v19.2d, v29.2s, v4.2s
  smlal2 v20.2d, v17.4s, v27.4s
  smlal v21.2d, v3.2s, v7.2s
  rshrn v28.2s, v21.2d, #22
  smlal2 v20.2d, v29.4s, v4.4s
  add x13, x13, #32
  smlal v23.2d, v16.2s, v31.2s
  smlal v23.2d, v25.2s, v1.2s
  uzp1 v2.4s, v21.4s, v23.4s
  rshrn v18.2s, v6.2d, #22
  smlal2 v22.2d, v3.4s, v7.4s
  smlal v5.2d, v30.2s, v8.2s
  rshrn v27.2s, v22.2d, #22
  rshrn2 v28.4s, v23.2d, #22
  sqrdmulh v23.4s, v28.4s, v0.s[1]
  smlal2 v24.2d, v16.4s, v31.4s
  rshrn v17.2s, v5.2d, #22
  add x10, x10, #32
  rshrn2 v17.4s, v19.2d, #22
  smlal2 v24.2d, v25.4s, v1.4s
  rshrn2 v27.4s, v24.2d, #22
  rshrn2 v18.4s, v20.2d, #22
  sqrdmulh v29.4s, v27.4s, v0.s[1]
  sqrdmulh v1.4s, v18.4s, v0.s[1]
  uzp1 v30.4s, v6.4s, v20.4s
  add x9, x9, #32
  uzp1 v16.4s, v22.4s, v24.4s
  add x15, x15, #32
  uzp1 v7.4s, v5.4s, v19.4s
  sqrdmulh v4.4s, v17.4s, v0.s[1]
  mls v7.4s, v4.4s, v0.s[0]
  mls v30.4s, v1.4s, v0.s[0]
  stp q7, q30, [x6], #32
  mls v2.4s, v23.4s, v0.s[0]
  mls v16.4s, v29.4s, v0.s[0]
  stp q2, q16, [x6], #32
  subs x12, x12, #1
  b.ne Lfastpq_dsa_products8_wide_loop1
  ret
FASTP_END fastpq_dsa_products8_wide

FASTP_TEXT fastpq_dsa_commit_end44_wide
/* With b = w + gamma2 modulo q in [0, q), r1 = floor((b - 1) / 2 gamma2), or 0 for b = 0, and r0 + gamma2 = b - r1 2 gamma2:
 * the last interval needs no case of its own. From -w at x8 to w1 at x6 and low at x7. */
  .p2align 6
FASTP_STATIC fastpq_dsa_commit_end44_wide
  movz w9, #21505
  movk w9, #129, lsl #16
  dup v2.4s, w9
  movz w13, #29696
  movz w11, #47616
  dup v0.8h, w11
  movz w12, #704
  movk w12, #11275, lsl #16
  FASTP_ADR x10, Ldsa_wide_threes
  movk w13, #1, lsl #16
  dup v1.4s, w13
  dup v3.4s, w12
  ldr q4, [x10]
  movz x14, #8
  .p2align 4
Lfastpq_dsa_commit_end44_wide_loop1:
  ldp q28, q26, [x8, #256]
  ldp q25, q17, [x8, #512]
  ldp q27, q21, [x8]
  sub v22.4s, v2.4s, v27.4s
  sub v19.4s, v1.4s, v26.4s
  sub v16.4s, v2.4s, v17.4s
  sub v31.4s, v1.4s, v17.4s
  sub v29.4s, v2.4s, v28.4s
  sub v30.4s, v2.4s, v21.4s
  sub v24.4s, v2.4s, v25.4s
  sub v5.4s, v2.4s, v26.4s
  sub v25.4s, v1.4s, v25.4s
  sub v27.4s, v1.4s, v27.4s
  umin v5.4s, v19.4s, v5.4s
  sub v17.4s, v1.4s, v28.4s
  sub v18.4s, v1.4s, v21.4s
  umin v26.4s, v31.4s, v16.4s
  umin v28.4s, v18.4s, v30.4s
  ldp q21, q20, [x8, #768]
  sub v19.4s, v1.4s, v21.4s
  sub v21.4s, v2.4s, v21.4s
  sub v30.4s, v1.4s, v20.4s
  sub v20.4s, v2.4s, v20.4s
  umin v7.4s, v17.4s, v29.4s
  umin v20.4s, v30.4s, v20.4s
  umin v17.4s, v25.4s, v24.4s
  sqdmulh v23.4s, v17.4s, v3.4s
  sqdmulh v18.4s, v26.4s, v3.4s
  umin v16.4s, v27.4s, v22.4s
  sqdmulh v29.4s, v5.4s, v3.4s
  umin v22.4s, v19.4s, v21.4s
  sqdmulh v6.4s, v7.4s, v3.4s
  sqdmulh v31.4s, v28.4s, v3.4s
  uzp2 v24.8h, v31.8h, v29.8h
  sqdmulh v19.4s, v16.4s, v3.4s
  sqdmulh v31.4s, v22.4s, v3.4s
  uzp2 v30.8h, v23.8h, v31.8h
  shl v23.8h, v30.8h, #2
  uzp2 v29.8h, v19.8h, v6.8h
  sqdmulh v6.4s, v20.4s, v3.4s
  shl v25.8h, v29.8h, #2
  umlsl v16.4s, v25.4h, v0.4h
  uzp1 v31.16b, v29.16b, v30.16b
  uzp2 v27.8h, v18.8h, v6.8h
  shl v29.8h, v24.8h, #2
  shl v19.8h, v27.8h, #2
  uzp1 v18.16b, v24.16b, v27.16b
  ushr v6.8h, v31.8h, #8
  umlsl v17.4s, v23.4h, v0.4h
  sli v31.8h, v6.8h, #6
  umlsl2 v7.4s, v25.8h, v0.8h
  ushr v27.8h, v18.8h, #8
  umlsl v26.4s, v19.4h, v0.4h
  ushr v25.4s, v31.4s, #16
  umlsl2 v5.4s, v29.8h, v0.8h
  umlsl v28.4s, v29.4h, v0.4h
  sli v31.4s, v25.4s, #12
  stp q16, q7, [x7], #32
  sli v18.8h, v27.8h, #6
  tbl v30.16b, {v31.16b}, v4.16b
  umlsl2 v22.4s, v23.8h, v0.8h
  stp q17, q22, [x7], #32
  add x8, x8, #32
  stp q28, q5, [x7], #32
  str q30, [x6], #12
  ushr v23.4s, v18.4s, #16
  umlsl2 v20.4s, v19.8h, v0.8h
  sli v18.4s, v23.4s, #12
  tbl v16.16b, {v18.16b}, v4.16b
  str q16, [x6], #12
  stp q26, q20, [x7], #32
  subs x14, x14, #1
  b.ne Lfastpq_dsa_commit_end44_wide_loop1
  ret
FASTP_END fastpq_dsa_commit_end44_wide

FASTP_TEXT fastpq_dsa_verify_end44_wide
/* With a = w modulo q, u = floor((a - 1) / gamma2) modulo 2m indexes the half interval, and UseHint returns
 * ((u xor h) + 1) >> 1 modulo m. With b = -w modulo q, u = 2m - 1 - floor((max(b, 1) - 1) / gamma2).
 * From -w at x7 to w1 at x6, which holds the hints on entry. For public data. */
  .p2align 6
FASTP_STATIC fastpq_dsa_verify_end44_wide
  movz x12, #8
  movz w8, #1409
  movi v5.16b, #44
  FASTP_ADR x10, Ldsa_wide_bits
  ldp q17, q16, [x10]
  movi v4.16b, #87
  FASTP_ADR x11, Ldsa_wide_threes
  movk w8, #22550, lsl #16
  dup v7.4s, w8
  movz w9, #57345
  ldr q18, [x11]
  movi v3.16b, #2
  movk w9, #127, lsl #16
  movi v2.16b, #1
  ldp q0, q1, [x6]
  dup v6.4s, w9
  .p2align 4
Lfastpq_dsa_verify_end44_wide_loop1:
  ldp q21, q31, [x7]
  tbl v27.16b, {v0.16b, v1.16b}, v17.16b
  add v17.16b, v17.16b, v3.16b
  ldp q26, q19, [x7, #256]
  add v29.4s, v31.4s, v6.4s
  add v20.4s, v26.4s, v6.4s
  cmtst v27.16b, v27.16b, v16.16b
  add v8.4s, v21.4s, v6.4s
  ldp q22, q30, [x7, #512]
  add v9.4s, v30.4s, v6.4s
  add v24.4s, v22.4s, v6.4s
  tbl v10.16b, {v0.16b, v1.16b}, v17.16b
  umin v25.4s, v22.4s, v24.4s
  umin v26.4s, v26.4s, v20.4s
  umin v31.4s, v31.4s, v29.4s
  ldp q20, q23, [x7, #768]
  add v24.4s, v20.4s, v6.4s
  umin v28.4s, v20.4s, v24.4s
  umin v20.4s, v21.4s, v8.4s
  add v8.4s, v19.4s, v6.4s
  add v29.4s, v23.4s, v6.4s
  umin v29.4s, v23.4s, v29.4s
  sqdmulh v21.4s, v20.4s, v7.4s
  umin v8.4s, v19.4s, v8.4s
  sqdmulh v8.4s, v8.4s, v7.4s
  sqdmulh v29.4s, v29.4s, v7.4s
  sqdmulh v24.4s, v28.4s, v7.4s
  ushr v20.16b, v27.16b, #7
  sqdmulh v25.4s, v25.4s, v7.4s
  uzp2 v25.8h, v25.8h, v24.8h
  sqdmulh v22.4s, v31.4s, v7.4s
  sqdmulh v31.4s, v26.4s, v7.4s
  umin v19.4s, v30.4s, v9.4s
  uzp2 v31.8h, v21.8h, v31.8h
  uzp1 v24.16b, v31.16b, v25.16b
  sub v21.16b, v4.16b, v24.16b
  eor v23.16b, v21.16b, v20.16b
  uhadd v28.16b, v23.16b, v2.16b
  cmeq v31.16b, v28.16b, v5.16b
  bic v9.16b, v28.16b, v31.16b
  ushr v26.8h, v9.8h, #8
  uzp2 v24.8h, v22.8h, v8.8h
  sli v9.8h, v26.8h, #6
  sqdmulh v30.4s, v19.4s, v7.4s
  uzp2 v26.8h, v30.8h, v29.8h
  cmtst v20.16b, v10.16b, v16.16b
  ushr v20.16b, v20.16b, #7
  add x7, x7, #32
  uzp1 v10.16b, v24.16b, v26.16b
  sub v30.16b, v4.16b, v10.16b
  eor v23.16b, v30.16b, v20.16b
  ushr v28.4s, v9.4s, #16
  sli v9.4s, v28.4s, #12
  uhadd v24.16b, v23.16b, v2.16b
  cmeq v21.16b, v24.16b, v5.16b
  tbl v10.16b, {v9.16b}, v18.16b
  str q10, [x6], #12
  add v17.16b, v17.16b, v3.16b
  bic v24.16b, v24.16b, v21.16b
  ushr v20.8h, v24.8h, #8
  sli v24.8h, v20.8h, #6
  ushr v28.4s, v24.4s, #16
  sli v24.4s, v28.4s, #12
  tbl v29.16b, {v24.16b}, v18.16b
  str q29, [x6], #12
  subs x12, x12, #1
  b.ne Lfastpq_dsa_verify_end44_wide_loop1
  ret
FASTP_END fastpq_dsa_verify_end44_wide

FASTP_TEXT fastpq_dsa_mask_ntt17_wide
/* The negated NTT of a mask, bounded by 4.2 q in absolute value. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_mask_ntt17_wide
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
  mov x6, x2
  mov x7, x1
  bl fastpq_dsa_mask_head17_wide
  mov x6, x0
  mov x7, x2
  bl fastpq_dsa_forward_tail_wide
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
FASTP_END fastpq_dsa_mask_ntt17_wide

FASTP_TEXT fastpq_dsa_mask_head17_wide
/* The first NTT layers for the mask at x7, stored to x6. */
  .p2align 6
FASTP_STATIC fastpq_dsa_mask_head17_wide
  FASTP_ADR x11, Ldsa_wide_fields18
  movz x10, #4
  add x7, x7, #256
  ldp q1, q8, [x11]
  FASTP_ADR x8, Ldsa_wide_head
  ldr q3, [x8]
  ldr q2, [x11, #32]
  add x11, x7, #256
  .p2align 4
Lfastpq_dsa_mask_head17_wide_loop1:
  ldur q13, [x7, #104]
  ldur q7, [x7, #-184]
  ldr q11, [x8, #128]
  ldur q30, [x11, #28]
  tbl v30.16b, {v30.16b}, v1.16b
  ldur q19, [x7, #68]
  ldur q4, [x7, #-220]
  ldur q6, [x11, #-44]
  tbl v6.16b, {v6.16b}, v1.16b
  tbl v20.16b, {v19.16b}, v1.16b
  ldur q27, [x7, #140]
  tbl v0.16b, {v13.16b}, v1.16b
  ushl v29.4s, v30.4s, v2.4s
  tbl v21.16b, {v4.16b}, v1.16b
  ushl v13.4s, v0.4s, v2.4s
  tbl v19.16b, {v27.16b}, v1.16b
  ldr q8, [x8, #128]
  ldr q28, [x8, #128]
  ldur q16, [x7, #-76]
  ldr q30, [x7, #32]
  ushl v24.4s, v20.4s, v2.4s
  ldur q5, [x11, #-8]
  tbl v26.16b, {v5.16b}, v1.16b
  ushl v12.4s, v26.4s, v2.4s
  ushl v26.4s, v6.4s, v2.4s
  usra v8.4s, v24.4s, #14
  ldur q10, [x7, #-40]
  tbl v23.16b, {v7.16b}, v1.16b
  usra v28.4s, v29.4s, #14
  ldur q20, [x11, #-80]
  sqrdmulh v27.4s, v28.4s, v3.s[3]
  mul v24.4s, v8.4s, v3.s[2]
  mul v29.4s, v28.4s, v3.s[2]
  ldr q25, [x8, #128]
  tbl v9.16b, {v30.16b}, v1.16b
  ldur q30, [x7, #-4]
  tbl v0.16b, {v30.16b}, v1.16b
  ldr q17, [x8, #128]
  tbl v10.16b, {v10.16b}, v1.16b
  ldr q4, [x8, #128]
  tbl v28.16b, {v20.16b}, v1.16b
  ushl v19.4s, v19.4s, v2.4s
  usra v25.4s, v26.4s, #14
  sqrdmulh v31.4s, v25.4s, v3.s[3]
  usra v4.4s, v12.4s, #14
  ushl v22.4s, v21.4s, v2.4s
  tbl v18.16b, {v16.16b}, v1.16b
  sqrdmulh v12.4s, v8.4s, v3.s[3]
  ushl v30.4s, v0.4s, v2.4s
  ushl v26.4s, v28.4s, v2.4s
  ldur q5, [x7, #-148]
  ldr q28, [x8, #128]
  ldr q16, [x8, #128]
  usra v17.4s, v13.4s, #14
  mls v24.4s, v12.4s, v3.s[0]
  ldur q6, [x7, #-112]
  tbl v21.16b, {v6.16b}, v1.16b
  ushl v9.4s, v9.4s, v2.4s
  usra v16.4s, v9.4s, #14
  ushl v9.4s, v10.4s, v2.4s
  ldr q7, [x8, #128]
  ldr q12, [x8, #128]
  ldr q20, [x8, #128]
  sqrdmulh v0.4s, v4.4s, v3.s[3]
  usra v7.4s, v26.4s, #14
  mls v29.4s, v27.4s, v3.s[0]
  ushl v18.4s, v18.4s, v2.4s
  mul v27.4s, v4.4s, v3.s[2]
  tbl v5.16b, {v5.16b}, v1.16b
  mul v25.4s, v25.4s, v3.s[2]
  usra v12.4s, v19.4s, #14
  usra v28.4s, v22.4s, #14
  mul v10.4s, v12.4s, v3.s[2]
  ldr q19, [x8, #128]
  usra v19.4s, v30.4s, #14
  add v22.4s, v19.4s, v29.4s
  ldr q26, [x8, #16]
  mls v27.4s, v0.4s, v3.s[0]
  ushl v4.4s, v23.4s, v2.4s
  sqrdmulh v8.4s, v7.4s, v3.s[3]
  ldur q30, [x7, #-256]
  mul v13.4s, v16.4s, v3.s[2]
  sqrdmulh v23.4s, v12.4s, v3.s[3]
  ldr q6, [x8, #128]
  sub v29.4s, v19.4s, v29.4s
  sqrdmulh v19.4s, v22.4s, v26.s[1]
  tbl v30.16b, {v30.16b}, v1.16b
  ushl v0.4s, v5.4s, v2.4s
  usra v20.4s, v9.4s, #14
  sqrdmulh v9.4s, v16.4s, v3.s[3]
  ldr q16, [x8, #128]
  usra v16.4s, v18.4s, #14
  usra v6.4s, v0.4s, #14
  ushl v30.4s, v30.4s, v2.4s
  mul v0.4s, v22.4s, v26.s[0]
  usra v11.4s, v30.4s, #14
  mls v25.4s, v31.4s, v3.s[0]
  sqrdmulh v22.4s, v17.4s, v3.s[3]
  mls v0.4s, v19.4s, v3.s[0]
  ldr q30, [x8, #128]
  mls v13.4s, v9.4s, v3.s[0]
  mul v7.4s, v7.4s, v3.s[2]
  usra v30.4s, v4.4s, #14
  ushl v21.4s, v21.4s, v2.4s
  mul v17.4s, v17.4s, v3.s[2]
  mls v10.4s, v23.4s, v3.s[0]
  add v31.4s, v11.4s, v13.4s
  ldr q23, [x8, #128]
  mls v17.4s, v22.4s, v3.s[0]
  mls v7.4s, v8.4s, v3.s[0]
  add v19.4s, v20.4s, v27.4s
  add x7, x7, #9
  sub v5.4s, v20.4s, v27.4s
  mul v27.4s, v19.4s, v26.s[0]
  usra v23.4s, v21.4s, #14
  sqrdmulh v4.4s, v19.4s, v26.s[1]
  add v18.4s, v16.4s, v25.4s
  sqrdmulh v20.4s, v18.4s, v26.s[1]
  sub v22.4s, v16.4s, v25.4s
  sqrdmulh v21.4s, v22.4s, v26.s[3]
  add v8.4s, v6.4s, v10.4s
  mls v27.4s, v4.4s, v3.s[0]
  sub v4.4s, v11.4s, v13.4s
  add v13.4s, v8.4s, v0.4s
  sqrdmulh v11.4s, v5.4s, v26.s[3]
  ldr q16, [x8, #32]
  sub v12.4s, v8.4s, v0.4s
  sqrdmulh v9.4s, v29.4s, v26.s[3]
  add v0.4s, v23.4s, v7.4s
  sqrdmulh v19.4s, v0.4s, v26.s[1]
  mul v25.4s, v5.4s, v26.s[2]
  mul v5.4s, v29.4s, v26.s[2]
  sub v29.4s, v23.4s, v7.4s
  add v8.4s, v30.4s, v17.4s
  sub v30.4s, v30.4s, v17.4s
  sub v17.4s, v6.4s, v10.4s
  mls v5.4s, v9.4s, v3.s[0]
  sqrdmulh v23.4s, v13.4s, v16.s[1]
  mls v25.4s, v11.4s, v3.s[0]
  mul v9.4s, v13.4s, v16.s[0]
  mul v7.4s, v0.4s, v26.s[0]
  mul v22.4s, v22.4s, v26.s[2]
  add v6.4s, v17.4s, v5.4s
  sub v10.4s, v17.4s, v5.4s
  mul v18.4s, v18.4s, v26.s[0]
  mls v18.4s, v20.4s, v3.s[0]
  add v13.4s, v28.4s, v24.4s
  mul v17.4s, v12.4s, v16.s[2]
  sub v20.4s, v8.4s, v27.4s
  add v0.4s, v8.4s, v27.4s
  ldr q8, [x8, #48]
  mls v9.4s, v23.4s, v3.s[0]
  mul v5.4s, v29.4s, v26.s[2]
  sqrdmulh v23.4s, v12.4s, v16.s[3]
  sqrdmulh v11.4s, v29.4s, v26.s[3]
  sub v27.4s, v28.4s, v24.4s
  mls v7.4s, v19.4s, v3.s[0]
  mls v5.4s, v11.4s, v3.s[0]
  sqrdmulh v19.4s, v0.4s, v16.s[1]
  add v26.4s, v30.4s, v25.4s
  sub v29.4s, v30.4s, v25.4s
  sub v30.4s, v31.4s, v7.4s
  mul v12.4s, v29.4s, v8.s[2]
  mls v22.4s, v21.4s, v3.s[0]
  sqrdmulh v24.4s, v6.4s, v8.s[1]
  mls v17.4s, v23.4s, v3.s[0]
  add v11.4s, v27.4s, v22.4s
  sub v25.4s, v27.4s, v22.4s
  mul v23.4s, v0.4s, v16.s[0]
  mul v0.4s, v6.4s, v8.s[0]
  sqrdmulh v27.4s, v26.4s, v8.s[1]
  add v28.4s, v13.4s, v18.4s
  mul v22.4s, v10.4s, v8.s[2]
  sub v6.4s, v13.4s, v18.4s
  mul v18.4s, v26.4s, v8.s[0]
  add v26.4s, v28.4s, v9.4s
  sqrdmulh v10.4s, v10.4s, v8.s[3]
  add v21.4s, v31.4s, v7.4s
  sub v7.4s, v28.4s, v9.4s
  mls v23.4s, v19.4s, v3.s[0]
  add v9.4s, v21.4s, v23.4s
  mls v0.4s, v24.4s, v3.s[0]
  add v24.4s, v4.4s, v5.4s
  mls v18.4s, v27.4s, v3.s[0]
  ldr q27, [x8, #64]
  sqrdmulh v28.4s, v29.4s, v8.s[3]
  add v8.4s, v11.4s, v0.4s
  mls v12.4s, v28.4s, v3.s[0]
  sub v19.4s, v24.4s, v18.4s
  sub v4.4s, v4.4s, v5.4s
  sqrdmulh v31.4s, v20.4s, v16.s[3]
  mul v16.4s, v20.4s, v16.s[2]
  add v13.4s, v6.4s, v17.4s
  mls v16.4s, v31.4s, v3.s[0]
  sub v6.4s, v6.4s, v17.4s
  sqrdmulh v17.4s, v26.4s, v27.s[1]
  sqrdmulh v29.4s, v7.4s, v27.s[3]
  mul v5.4s, v26.4s, v27.s[0]
  mls v22.4s, v10.4s, v3.s[0]
  mls v5.4s, v17.4s, v3.s[0]
  mul v17.4s, v7.4s, v27.s[2]
  add v26.4s, v24.4s, v18.4s
  ldr q18, [x8, #80]
  add v28.4s, v9.4s, v5.4s
  mul v24.4s, v13.4s, v18.s[0]
  sub v10.4s, v9.4s, v5.4s
  mul v7.4s, v6.4s, v18.s[2]
  sub v23.4s, v21.4s, v23.4s
  ldr q20, [x8, #112]
  add v21.4s, v30.4s, v16.4s
  mls v17.4s, v29.4s, v3.s[0]
  ldr q31, [x8, #96]
  sub v9.4s, v11.4s, v0.4s
  sqrdmulh v5.4s, v6.4s, v18.s[3]
  stp q28, q10, [x6]
  sub v27.4s, v25.4s, v22.4s
  sqrdmulh v18.4s, v13.4s, v18.s[1]
  sqrdmulh v0.4s, v9.4s, v31.s[3]
  sub v11.4s, v23.4s, v17.4s
  add x11, x11, #9
  sub v29.4s, v4.4s, v12.4s
  sqrdmulh v13.4s, v8.4s, v31.s[1]
  mls v24.4s, v18.4s, v3.s[0]
  sub v6.4s, v21.4s, v24.4s
  add v24.4s, v21.4s, v24.4s
  mul v8.4s, v8.4s, v31.s[0]
  mul v10.4s, v9.4s, v31.s[2]
  add v28.4s, v25.4s, v22.4s
  add v9.4s, v4.4s, v12.4s
  mls v10.4s, v0.4s, v3.s[0]
  add v4.4s, v19.4s, v10.4s
  sub v12.4s, v19.4s, v10.4s
  add v21.4s, v23.4s, v17.4s
  sqrdmulh v18.4s, v27.4s, v20.s[3]
  mls v8.4s, v13.4s, v3.s[0]
  mul v13.4s, v27.4s, v20.s[2]
  stp q4, q12, [x6, #160]
  sub v0.4s, v30.4s, v16.4s
  mls v13.4s, v18.4s, v3.s[0]
  sub v18.4s, v29.4s, v13.4s
  mls v7.4s, v5.4s, v3.s[0]
  stp q21, q11, [x6, #32]
  add v17.4s, v26.4s, v8.4s
  sub v31.4s, v26.4s, v8.4s
  sqrdmulh v27.4s, v28.4s, v20.s[1]
  add v4.4s, v0.4s, v7.4s
  mul v28.4s, v28.4s, v20.s[0]
  stp q17, q31, [x6, #128]
  mls v28.4s, v27.4s, v3.s[0]
  add v19.4s, v9.4s, v28.4s
  add v31.4s, v29.4s, v13.4s
  stp q31, q18, [x6, #224]
  stp q24, q6, [x6, #64]
  sub v10.4s, v9.4s, v28.4s
  stp q19, q10, [x6, #192]
  sub v12.4s, v0.4s, v7.4s
  stp q4, q12, [x6, #96]
  add x6, x6, #256
  subs x10, x10, #1
  b.ne Lfastpq_dsa_mask_head17_wide_loop1
  ret
FASTP_END fastpq_dsa_mask_head17_wide

FASTP_TEXT fastpq_dsa_commit_end16_wide
/* With b = w + gamma2 modulo q in [0, q), r1 = floor((b - 1) / 2 gamma2), or 0 for b = 0, and r0 + gamma2 = b - r1 2 gamma2:
 * the last interval needs no case of its own. From -w at x8 to w1 at x6 and low at x7. */
  .p2align 6
FASTP_STATIC fastpq_dsa_commit_end16_wide
  movz x13, #8
  movz w10, #57089
  movz w12, #65280
  movz w11, #65472
  movk w10, #131, lsl #16
  dup v0.8h, w11
  dup v2.4s, w10
  movz w9, #256
  movk w9, #4100, lsl #16
  dup v3.4s, w9
  movk w12, #3, lsl #16
  dup v1.4s, w12
  .p2align 4
Lfastpq_dsa_commit_end16_wide_loop1:
  ldp q16, q7, [x8]
  ldp q26, q27, [x8, #256]
  sub v4.4s, v1.4s, v26.4s
  sub v6.4s, v2.4s, v26.4s
  sub v29.4s, v1.4s, v16.4s
  sub v21.4s, v1.4s, v7.4s
  sub v23.4s, v2.4s, v16.4s
  ldp q24, q20, [x8, #768]
  ldp q19, q28, [x8, #512]
  sub v30.4s, v2.4s, v28.4s
  sub v22.4s, v1.4s, v24.4s
  sub v18.4s, v2.4s, v27.4s
  sub v31.4s, v1.4s, v20.4s
  sub v25.4s, v2.4s, v7.4s
  sub v26.4s, v2.4s, v24.4s
  umin v24.4s, v29.4s, v23.4s
  add x8, x8, #32
  umin v16.4s, v4.4s, v6.4s
  sub v7.4s, v1.4s, v27.4s
  sub v29.4s, v1.4s, v19.4s
  umin v5.4s, v22.4s, v26.4s
  sub v17.4s, v2.4s, v19.4s
  umin v7.4s, v7.4s, v18.4s
  sqdmulh v22.4s, v16.4s, v3.4s
  sub v23.4s, v2.4s, v20.4s
  sqdmulh v18.4s, v5.4s, v3.4s
  sub v26.4s, v1.4s, v28.4s
  umin v4.4s, v26.4s, v30.4s
  umin v31.4s, v31.4s, v23.4s
  umin v27.4s, v29.4s, v17.4s
  sqdmulh v30.4s, v4.4s, v3.4s
  sqdmulh v19.4s, v31.4s, v3.4s
  umin v25.4s, v21.4s, v25.4s
  sqdmulh v26.4s, v24.4s, v3.4s
  uzp2 v22.8h, v26.8h, v22.8h
  sqdmulh v26.4s, v7.4s, v3.4s
  uzp2 v19.8h, v30.8h, v19.8h
  sqdmulh v20.4s, v27.4s, v3.4s
  sqdmulh v17.4s, v25.4s, v3.4s
  uzp2 v21.8h, v17.8h, v26.8h
  shl v29.8h, v21.8h, #3
  shl v30.8h, v22.8h, #3
  uzp2 v17.8h, v20.8h, v18.8h
  umlsl2 v7.4s, v29.8h, v0.8h
  uzp1 v6.16b, v21.16b, v19.16b
  shl v20.8h, v17.8h, #3
  umlsl2 v5.4s, v20.8h, v0.8h
  umlsl v25.4s, v29.4h, v0.4h
  uzp1 v23.16b, v22.16b, v17.16b
  uzp2 v18.16b, v23.16b, v6.16b
  umlsl v24.4s, v30.4h, v0.4h
  umlsl v27.4s, v20.4h, v0.4h
  shl v20.8h, v19.8h, #3
  umlsl2 v16.4s, v30.8h, v0.8h
  stp q24, q16, [x7], #32
  uzp1 v19.16b, v23.16b, v6.16b
  sli v19.16b, v18.16b, #4
  str q19, [x6], #16
  stp q27, q5, [x7], #32
  stp q25, q7, [x7], #32
  umlsl2 v31.4s, v20.8h, v0.8h
  umlsl v4.4s, v20.4h, v0.4h
  stp q4, q31, [x7], #32
  subs x13, x13, #1
  b.ne Lfastpq_dsa_commit_end16_wide_loop1
  ret
FASTP_END fastpq_dsa_commit_end16_wide

FASTP_TEXT fastpq_dsa_verify_end16_wide
/* With a = w modulo q, u = floor((a - 1) / gamma2) modulo 2m indexes the half interval, and UseHint returns
 * ((u xor h) + 1) >> 1 modulo m. With b = -w modulo q, u = 2m - 1 - floor((max(b, 1) - 1) / gamma2).
 * From -w at x7 to w1 at x6, which holds the hints on entry. For public data. */
  .p2align 6
FASTP_STATIC fastpq_dsa_verify_end16_wide
  movz w8, #57345
  movz w9, #512
  ldp q0, q1, [x6]
  movi v2.16b, #1
  FASTP_ADR x10, Ldsa_wide_bits
  movi v3.16b, #2
  movi v4.16b, #31
  movk w8, #127, lsl #16
  movk w9, #8200, lsl #16
  movz x11, #8
  dup v6.4s, w8
  dup v7.4s, w9
  ldp q17, q16, [x10]
  .p2align 4
Lfastpq_dsa_verify_end16_wide_loop1:
  ldp q18, q19, [x7]
  ldp q20, q21, [x7, #256]
  ldp q22, q23, [x7, #512]
  add v24.4s, v18.4s, v6.4s
  add v25.4s, v20.4s, v6.4s
  add v26.4s, v22.4s, v6.4s
  ldp q27, q28, [x7, #768]
  add v29.4s, v27.4s, v6.4s
  add v30.4s, v19.4s, v6.4s
  add v31.4s, v21.4s, v6.4s
  add v5.4s, v23.4s, v6.4s
  add v8.4s, v28.4s, v6.4s
  add x7, x7, #32
  umin v18.4s, v18.4s, v24.4s
  umin v20.4s, v20.4s, v25.4s
  umin v22.4s, v22.4s, v26.4s
  umin v27.4s, v27.4s, v29.4s
  umin v19.4s, v19.4s, v30.4s
  umin v21.4s, v21.4s, v31.4s
  umin v23.4s, v23.4s, v5.4s
  umin v28.4s, v28.4s, v8.4s
  sqdmulh v18.4s, v18.4s, v7.4s
  sqdmulh v20.4s, v20.4s, v7.4s
  tbl v24.16b, {v0.16b, v1.16b}, v17.16b
  add v17.16b, v17.16b, v3.16b
  sqdmulh v22.4s, v22.4s, v7.4s
  sqdmulh v27.4s, v27.4s, v7.4s
  sqdmulh v19.4s, v19.4s, v7.4s
  sqdmulh v21.4s, v21.4s, v7.4s
  cmtst v25.16b, v24.16b, v16.16b
  tbl v26.16b, {v0.16b, v1.16b}, v17.16b
  sqdmulh v23.4s, v23.4s, v7.4s
  sqdmulh v28.4s, v28.4s, v7.4s
  add v17.16b, v17.16b, v3.16b
  uzp2 v29.8h, v18.8h, v20.8h
  ushr v30.16b, v25.16b, #7
  cmtst v31.16b, v26.16b, v16.16b
  uzp2 v5.8h, v22.8h, v27.8h
  uzp2 v24.8h, v19.8h, v21.8h
  ushr v18.16b, v31.16b, #7
  uzp1 v20.16b, v29.16b, v5.16b
  uzp2 v25.8h, v23.8h, v28.8h
  sub v26.16b, v4.16b, v20.16b
  uzp1 v22.16b, v24.16b, v25.16b
  sub v27.16b, v4.16b, v22.16b
  eor v19.16b, v26.16b, v30.16b
  uhadd v26.16b, v19.16b, v2.16b
  eor v21.16b, v27.16b, v18.16b
  uhadd v27.16b, v21.16b, v2.16b
  uzp1 v31.16b, v26.16b, v27.16b
  uzp2 v5.16b, v26.16b, v27.16b
  sli v31.16b, v5.16b, #4
  str q31, [x6], #16
  subs x11, x11, #1
  b.ne Lfastpq_dsa_verify_end16_wide_loop1
  ret
FASTP_END fastpq_dsa_verify_end16_wide

FASTP_TEXT fastpq_dsa_mask_ntt19_wide
/* The negated NTT of a mask, bounded by 4.2 q in absolute value. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_mask_ntt19_wide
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
  mov x6, x2
  mov x7, x1
  bl fastpq_dsa_mask_head19_wide
  mov x6, x0
  mov x7, x2
  bl fastpq_dsa_forward_tail_wide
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
FASTP_END fastpq_dsa_mask_ntt19_wide

FASTP_TEXT fastpq_dsa_mask_head19_wide
/* The first NTT layers for the mask at x7, stored to x6. */
  .p2align 6
FASTP_STATIC fastpq_dsa_mask_head19_wide
  FASTP_ADR x9, Ldsa_wide_fields20
  add x7, x7, #256
  add x11, x7, #256
  ldr q2, [x9, #32]
  movz x10, #4
  FASTP_ADR x8, Ldsa_wide_head
  ldr q3, [x8]
  ldp q1, q13, [x9]
  .p2align 4
Lfastpq_dsa_mask_head19_wide_loop1:
  ldur q17, [x11, #88]
  ldur q30, [x7, #104]
  ldr q4, [x7, #144]
  ldr q27, [x8, #144]
  ldr q22, [x8, #144]
  tbl v20.16b, {v30.16b}, v1.16b
  ldur q26, [x7, #184]
  ldr q21, [x7, #64]
  ushl v8.4s, v20.4s, v2.4s
  tbl v12.16b, {v17.16b}, v1.16b
  ldur q13, [x11, #8]
  tbl v31.16b, {v13.16b}, v1.16b
  ldr q28, [x11, #48]
  tbl v30.16b, {v21.16b}, v1.16b
  ushl v12.4s, v12.4s, v2.4s
  ldur q6, [x7, #-216]
  ldur q16, [x7, #24]
  ldur q20, [x7, #-96]
  ushl v31.4s, v31.4s, v2.4s
  tbl v25.16b, {v28.16b}, v1.16b
  tbl v10.16b, {v4.16b}, v1.16b
  tbl v9.16b, {v26.16b}, v1.16b
  usra v22.4s, v8.4s, #12
  ldr q11, [x8, #144]
  usra v11.4s, v12.4s, #12
  ldr q17, [x8, #144]
  ldr q24, [x8, #144]
  tbl v5.16b, {v20.16b}, v1.16b
  ldur q21, [x7, #-176]
  tbl v13.16b, {v21.16b}, v1.16b
  ldur q12, [x11, #-32]
  tbl v26.16b, {v12.16b}, v1.16b
  ushl v18.4s, v9.4s, v2.4s
  sqrdmulh v8.4s, v22.4s, v3.s[3]
  ldur q0, [x7, #-136]
  ldur q19, [x7, #-56]
  ushl v29.4s, v30.4s, v2.4s
  tbl v4.16b, {v16.16b}, v1.16b
  ushl v9.4s, v10.4s, v2.4s
  mul v23.4s, v22.4s, v3.s[2]
  tbl v16.16b, {v19.16b}, v1.16b
  usra v24.4s, v31.4s, #12
  tbl v6.16b, {v6.16b}, v1.16b
  ldur q7, [x7, #-256]
  tbl v28.16b, {v7.16b}, v1.16b
  usra v27.4s, v29.4s, #12
  ldr q22, [x8, #144]
  ldr q12, [x8, #144]
  ushl v20.4s, v25.4s, v2.4s
  ldr q19, [x8, #144]
  sqrdmulh v31.4s, v24.4s, v3.s[3]
  usra v17.4s, v9.4s, #12
  ldur q9, [x7, #-16]
  mul v30.4s, v24.4s, v3.s[2]
  ushl v21.4s, v16.4s, v2.4s
  ushl v26.4s, v26.4s, v2.4s
  ldr q25, [x8, #144]
  usra v25.4s, v26.4s, #12
  usra v22.4s, v18.4s, #12
  ushl v29.4s, v4.4s, v2.4s
  tbl v9.16b, {v9.16b}, v1.16b
  ldr q18, [x8, #144]
  tbl v0.16b, {v0.16b}, v1.16b
  ushl v9.4s, v9.4s, v2.4s
  mls v30.4s, v31.4s, v3.s[0]
  ldr q7, [x8, #144]
  usra v18.4s, v29.4s, #12
  sqrdmulh v31.4s, v11.4s, v3.s[3]
  mul v16.4s, v11.4s, v3.s[2]
  ldr q4, [x8, #144]
  sqrdmulh v10.4s, v27.4s, v3.s[3]
  ushl v26.4s, v13.4s, v2.4s
  mls v23.4s, v8.4s, v3.s[0]
  ushl v11.4s, v0.4s, v2.4s
  sqrdmulh v13.4s, v17.4s, v3.s[3]
  add x7, x7, #10
  mls v16.4s, v31.4s, v3.s[0]
  ushl v31.4s, v6.4s, v2.4s
  sqrdmulh v6.4s, v22.4s, v3.s[3]
  usra v7.4s, v20.4s, #12
  mul v17.4s, v17.4s, v3.s[2]
  usra v12.4s, v31.4s, #12
  usra v4.4s, v21.4s, #12
  sqrdmulh v20.4s, v7.4s, v3.s[3]
  sub v31.4s, v4.4s, v30.4s
  sqrdmulh v29.4s, v25.4s, v3.s[3]
  mul v0.4s, v7.4s, v3.s[2]
  ldr q7, [x8, #144]
  ldr q21, [x8, #144]
  add v24.4s, v18.4s, v16.4s
  usra v19.4s, v26.4s, #12
  ushl v26.4s, v28.4s, v2.4s
  ldr q8, [x8, #144]
  usra v8.4s, v11.4s, #12
  mul v28.4s, v25.4s, v3.s[2]
  mls v28.4s, v29.4s, v3.s[0]
  mls v17.4s, v13.4s, v3.s[0]
  add v30.4s, v4.4s, v30.4s
  mul v4.4s, v22.4s, v3.s[2]
  mls v4.4s, v6.4s, v3.s[0]
  sub v29.4s, v19.4s, v17.4s
  ushl v11.4s, v5.4s, v2.4s
  ldr q5, [x8, #16]
  mul v13.4s, v27.4s, v3.s[2]
  mul v22.4s, v31.4s, v5.s[2]
  mls v0.4s, v20.4s, v3.s[0]
  mls v13.4s, v10.4s, v3.s[0]
  sub v10.4s, v18.4s, v16.4s
  sqrdmulh v6.4s, v31.4s, v5.s[3]
  usra v7.4s, v9.4s, #12
  usra v21.4s, v11.4s, #12
  sqrdmulh v31.4s, v24.4s, v5.s[1]
  ldr q18, [x8, #144]
  usra v18.4s, v26.4s, #12
  add v26.4s, v7.4s, v0.4s
  add v25.4s, v19.4s, v17.4s
  add v19.4s, v8.4s, v4.4s
  mul v16.4s, v24.4s, v5.s[0]
  ldr q27, [x8, #32]
  sqrdmulh v24.4s, v10.4s, v5.s[3]
  mls v16.4s, v31.4s, v3.s[0]
  add v20.4s, v21.4s, v28.4s
  add v31.4s, v18.4s, v13.4s
  mul v10.4s, v10.4s, v5.s[2]
  sqrdmulh v9.4s, v26.4s, v5.s[1]
  mls v22.4s, v6.4s, v3.s[0]
  sub v17.4s, v8.4s, v4.4s
  sub v4.4s, v18.4s, v13.4s
  mul v18.4s, v26.4s, v5.s[0]
  mls v10.4s, v24.4s, v3.s[0]
  sub v7.4s, v7.4s, v0.4s
  sub v13.4s, v21.4s, v28.4s
  sqrdmulh v6.4s, v30.4s, v5.s[1]
  add v0.4s, v19.4s, v16.4s
  sqrdmulh v26.4s, v0.4s, v27.s[1]
  mls v18.4s, v9.4s, v3.s[0]
  add v21.4s, v12.4s, v23.4s
  sqrdmulh v8.4s, v7.4s, v5.s[3]
  sub v24.4s, v12.4s, v23.4s
  mul v9.4s, v0.4s, v27.s[0]
  mul v0.4s, v7.4s, v5.s[2]
  add v28.4s, v25.4s, v18.4s
  sub v25.4s, v25.4s, v18.4s
  mul v18.4s, v30.4s, v5.s[0]
  sqrdmulh v7.4s, v20.4s, v5.s[1]
  mul v20.4s, v20.4s, v5.s[0]
  mls v18.4s, v6.4s, v3.s[0]
  mls v9.4s, v26.4s, v3.s[0]
  add v26.4s, v21.4s, v18.4s
  mul v12.4s, v25.4s, v27.s[2]
  sqrdmulh v23.4s, v28.4s, v27.s[1]
  sub v6.4s, v21.4s, v18.4s
  sub v11.4s, v19.4s, v16.4s
  mls v20.4s, v7.4s, v3.s[0]
  mls v0.4s, v8.4s, v3.s[0]
  add v30.4s, v17.4s, v10.4s
  sub v17.4s, v17.4s, v10.4s
  mul v7.4s, v13.4s, v5.s[2]
  sqrdmulh v21.4s, v13.4s, v5.s[3]
  add v8.4s, v31.4s, v20.4s
  sub v18.4s, v31.4s, v20.4s
  sqrdmulh v5.4s, v11.4s, v27.s[3]
  sqrdmulh v16.4s, v25.4s, v27.s[3]
  sub v10.4s, v29.4s, v0.4s
  add v19.4s, v26.4s, v9.4s
  ldr q31, [x8, #48]
  sqrdmulh v25.4s, v30.4s, v31.s[1]
  add v0.4s, v29.4s, v0.4s
  mul v13.4s, v28.4s, v27.s[0]
  add v29.4s, v24.4s, v22.4s
  mls v12.4s, v16.4s, v3.s[0]
  mul v20.4s, v30.4s, v31.s[0]
  add v28.4s, v18.4s, v12.4s
  sub v18.4s, v18.4s, v12.4s
  sqrdmulh v16.4s, v17.4s, v31.s[3]
  mul v30.4s, v11.4s, v27.s[2]
  mls v20.4s, v25.4s, v3.s[0]
  mls v7.4s, v21.4s, v3.s[0]
  mul v21.4s, v17.4s, v31.s[2]
  sub v11.4s, v24.4s, v22.4s
  sub v22.4s, v26.4s, v9.4s
  ldr q9, [x8, #64]
  add v24.4s, v4.4s, v7.4s
  sub v7.4s, v4.4s, v7.4s
  mls v30.4s, v5.4s, v3.s[0]
  sqrdmulh v4.4s, v19.4s, v9.s[1]
  mls v13.4s, v23.4s, v3.s[0]
  add v23.4s, v6.4s, v30.4s
  sub v27.4s, v29.4s, v20.4s
  sqrdmulh v12.4s, v0.4s, v31.s[1]
  mul v26.4s, v0.4s, v31.s[0]
  mul v0.4s, v22.4s, v9.s[2]
  add v5.4s, v29.4s, v20.4s
  mls v21.4s, v16.4s, v3.s[0]
  ldr q16, [x8, #80]
  add v25.4s, v11.4s, v21.4s
  sub v20.4s, v6.4s, v30.4s
  mul v17.4s, v19.4s, v9.s[0]
  sqrdmulh v9.4s, v22.4s, v9.s[3]
  sub v19.4s, v11.4s, v21.4s
  add v6.4s, v8.4s, v13.4s
  mls v26.4s, v12.4s, v3.s[0]
  sub v8.4s, v8.4s, v13.4s
  mls v17.4s, v4.4s, v3.s[0]
  sqrdmulh v4.4s, v10.4s, v31.s[3]
  add v11.4s, v6.4s, v17.4s
  sub v13.4s, v6.4s, v17.4s
  mul v31.4s, v10.4s, v31.s[2]
  mls v31.4s, v4.4s, v3.s[0]
  ldr q12, [x8, #112]
  sub v10.4s, v24.4s, v26.4s
  ldr q4, [x8, #96]
  mls v0.4s, v9.4s, v3.s[0]
  add x11, x11, #10
  sqrdmulh v6.4s, v5.4s, v4.s[1]
  mul v30.4s, v23.4s, v16.s[0]
  mul v29.4s, v5.4s, v4.s[0]
  sqrdmulh v23.4s, v23.4s, v16.s[1]
  stp q11, q13, [x6]
  mls v30.4s, v23.4s, v3.s[0]
  add v13.4s, v28.4s, v30.4s
  add v26.4s, v24.4s, v26.4s
  mul v5.4s, v27.4s, v4.s[2]
  sqrdmulh v17.4s, v27.4s, v4.s[3]
  sqrdmulh v22.4s, v25.4s, v12.s[1]
  mls v5.4s, v17.4s, v3.s[0]
  add v17.4s, v10.4s, v5.4s
  sub v21.4s, v7.4s, v31.4s
  add v11.4s, v7.4s, v31.4s
  sub v23.4s, v10.4s, v5.4s
  mul v27.4s, v25.4s, v12.s[0]
  mls v29.4s, v6.4s, v3.s[0]
  sub v6.4s, v26.4s, v29.4s
  mls v27.4s, v22.4s, v3.s[0]
  sqrdmulh v31.4s, v20.4s, v16.s[3]
  sub v7.4s, v8.4s, v0.4s
  add v9.4s, v8.4s, v0.4s
  stp q9, q7, [x6, #32]
  mul v10.4s, v20.4s, v16.s[2]
  add v7.4s, v26.4s, v29.4s
  sqrdmulh v5.4s, v19.4s, v12.s[3]
  add v20.4s, v11.4s, v27.4s
  sub v29.4s, v28.4s, v30.4s
  stp q13, q29, [x6, #64]
  sub v4.4s, v11.4s, v27.4s
  mul v24.4s, v19.4s, v12.s[2]
  mls v24.4s, v5.4s, v3.s[0]
  stp q7, q6, [x6, #128]
  stp q20, q4, [x6, #192]
  sub v29.4s, v21.4s, v24.4s
  stp q17, q23, [x6, #160]
  mls v10.4s, v31.4s, v3.s[0]
  sub v22.4s, v18.4s, v10.4s
  add v25.4s, v18.4s, v10.4s
  add v0.4s, v21.4s, v24.4s
  stp q25, q22, [x6, #96]
  stp q0, q29, [x6, #224]
  add x6, x6, #256
  subs x10, x10, #1
  b.ne Lfastpq_dsa_mask_head19_wide_loop1
  ret
FASTP_END fastpq_dsa_mask_head19_wide

FASTP_TEXT fastpq_dsa_z_ntt44_wide
/* As for a mask, with the check of the norm. For public data. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_z_ntt44_wide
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
  movz x8, #16
  FASTP_ADR x4, Ldsa_wide_fields18
  ldp q20, q26, [x4]
  movz w17, #65458
  movk w17, #1, lsl #16
  FASTP_ADR x6, Ldsa_wide_head
  add x7, x2, #1024
  movi v0.2d, #0
  dup v24.4s, w17
  ldr q3, [x4, #32]
  .p2align 4
Lfastpq_dsa_z_ntt44_wide_loop1:
  ldr q25, [x1]
  ldur q18, [x1, #9]
  ldur q30, [x1, #18]
  ldur q17, [x1, #20]
  tbl v22.16b, {v25.16b}, v20.16b
  tbl v16.16b, {v30.16b}, v20.16b
  tbl v21.16b, {v18.16b}, v20.16b
  ushl v29.4s, v22.4s, v3.4s
  ushl v19.4s, v16.4s, v3.4s
  ushl v9.4s, v21.4s, v3.4s
  ldr q8, [x6, #128]
  tbl v5.16b, {v17.16b}, v26.16b
  ushl v1.4s, v5.4s, v3.4s
  usra v8.4s, v9.4s, #14
  ldr q15, [x6, #128]
  ldr q4, [x6, #128]
  ldr q14, [x6, #128]
  usra v14.4s, v29.4s, #14
  stp q14, q8, [x7], #32
  abs v6.4s, v14.4s
  abs v30.4s, v8.4s
  usra v15.4s, v1.4s, #14
  abs v31.4s, v15.4s
  usra v4.4s, v19.4s, #14
  cmge v9.4s, v31.4s, v24.4s
  cmge v21.4s, v30.4s, v24.4s
  stp q4, q15, [x7], #32
  cmge v2.4s, v6.4s, v24.4s
  abs v8.4s, v4.4s
  cmge v6.4s, v8.4s, v24.4s
  orr v28.16b, v0.16b, v2.16b
  add x1, x1, #36
  orr v12.16b, v28.16b, v21.16b
  orr v6.16b, v12.16b, v6.16b
  orr v0.16b, v6.16b, v9.16b
  subs x8, x8, #1
  b.ne Lfastpq_dsa_z_ntt44_wide_loop1
  add x7, x2, #1024
  mov x6, x2
  ext v19.16b, v0.16b, v0.16b, #8
  orr v0.16b, v0.16b, v19.16b
  cmtst v18.2d, v0.2d, v0.2d
  ushr v13.2d, v18.2d, #63
  umov x3, v13.d[0]
  bl fastpq_dsa_plain_head_wide
  mov x6, x0
  mov x7, x2
  bl fastpq_dsa_forward_tail_wide
  mov x0, x3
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
FASTP_END fastpq_dsa_z_ntt44_wide

FASTP_TEXT fastpq_dsa_key_row44_wide
/* A row of t, rounded and packed. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_key_row44_wide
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
  mov x6, x5
  mov x7, x2
  mov x8, x3
  add x9, x2, #3072
  add x10, x3, #3072
  bl fastpq_dsa_products4_wide
  add x6, x5, #1024
  add x7, x5, #0
  bl fastpq_dsa_row_head_wide
  add x6, x5, #0
  add x7, x5, #1024
  bl fastpq_dsa_row_tail_wide
  mov x6, x0
  mov x7, x1
  mov x8, x4
  mov x9, x5
  bl fastpq_dsa_key_end_wide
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
FASTP_END fastpq_dsa_key_row44_wide

FASTP_TEXT fastpq_dsa_verify_row44_wide
/* A row of w, with c t1 as its last term. For public data. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_verify_row44_wide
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
  ldr x9, [x4, #1024]
  mov x6, x5
  mov x7, x1
  mov x8, x2
  mov x10, x4
  add x3, x3, x9
  mov x9, x3
  bl fastpq_dsa_products5_wide
  add x6, x5, #1024
  add x7, x5, #0
  bl fastpq_dsa_row_head_wide
  add x6, x5, #0
  add x7, x5, #1024
  bl fastpq_dsa_row_tail_wide
  mov x6, x0
  mov x7, x5
  bl fastpq_dsa_verify_end44_wide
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
FASTP_END fastpq_dsa_verify_row44_wide

FASTP_TEXT fastpq_dsa_commit_row44_wide
/* A row of w, its high part packed and its low part kept. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_commit_row44_wide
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
  add x9, x2, #3072
  add x10, x3, #3072
  bl fastpq_dsa_products4_wide
  add x6, x4, #1024
  add x7, x4, #0
  bl fastpq_dsa_row_head_wide
  add x6, x4, #0
  add x7, x4, #1024
  bl fastpq_dsa_row_tail_wide
  mov x6, x0
  mov x7, x1
  add x8, x4, #0
  bl fastpq_dsa_commit_end44_wide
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
FASTP_END fastpq_dsa_commit_row44_wide

FASTP_TEXT fastpq_dsa_verify_c44_wide
/* The negated NTT of c, followed by the address of the first tail. For public data. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_verify_c44_wide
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
  str x2, [x0, #1024]
  movi v0.2d, #0
  add x1, x3, #1024
  movz x5, #16
  .p2align 4
Lfastpq_dsa_verify_c44_wide_loop1:
  ldr q1, [x4], #16
  ssubl v2.8h, v0.8b, v1.8b
  ssubl2 v1.8h, v0.16b, v1.16b
  sxtl v3.4s, v2.4h
  sxtl2 v2.4s, v2.8h
  sxtl v4.4s, v1.4h
  sxtl2 v1.4s, v1.8h
  stp q3, q2, [x1], #32
  stp q4, q1, [x1], #32
  subs x5, x5, #1
  b.ne Lfastpq_dsa_verify_c44_wide_loop1
  mov x6, x3
  add x7, x3, #1024
  bl fastpq_dsa_plain_head_wide
  mov x6, x0
  mov x7, x3
  bl fastpq_dsa_forward_tail_wide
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
FASTP_END fastpq_dsa_verify_c44_wide

FASTP_TEXT fastpq_dsa_z_ntt65_wide
/* As for a mask, with the check of the norm. For public data. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_z_ntt65_wide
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
  FASTP_ADR x9, Ldsa_wide_fields20
  movz w11, #65340
  movk w11, #7, lsl #16
  add x6, x2, #1024
  ldp q2, q3, [x9]
  movz x7, #16
  FASTP_ADR x5, Ldsa_wide_head
  ldr q4, [x9, #32]
  dup v1.4s, w11
  movi v0.2d, #0
  .p2align 4
Lfastpq_dsa_z_ntt65_wide_loop1:
  ldr q6, [x1]
  tbl v19.16b, {v6.16b}, v2.16b
  ldur q15, [x1, #20]
  ldur q31, [x1, #10]
  tbl v16.16b, {v31.16b}, v2.16b
  ldur q8, [x1, #24]
  add x1, x1, #40
  tbl v7.16b, {v8.16b}, v3.16b
  ldr q26, [x5, #144]
  ushl v24.4s, v19.4s, v4.4s
  ushl v11.4s, v16.4s, v4.4s
  tbl v14.16b, {v15.16b}, v2.16b
  usra v26.4s, v24.4s, #12
  ldr q5, [x5, #144]
  usra v5.4s, v11.4s, #12
  abs v16.4s, v26.4s
  cmge v25.4s, v16.4s, v1.4s
  orr v10.16b, v0.16b, v25.16b
  ushl v18.4s, v14.4s, v4.4s
  ldr q28, [x5, #144]
  ushl v22.4s, v7.4s, v4.4s
  stp q26, q5, [x6], #32
  ldr q21, [x5, #144]
  usra v21.4s, v18.4s, #12
  usra v28.4s, v22.4s, #12
  abs v30.4s, v28.4s
  cmge v24.4s, v30.4s, v1.4s
  abs v30.4s, v21.4s
  abs v31.4s, v5.4s
  cmge v14.4s, v31.4s, v1.4s
  orr v29.16b, v10.16b, v14.16b
  cmge v25.4s, v30.4s, v1.4s
  orr v23.16b, v29.16b, v25.16b
  orr v0.16b, v23.16b, v24.16b
  stp q21, q28, [x6], #32
  subs x7, x7, #1
  b.ne Lfastpq_dsa_z_ntt65_wide_loop1
  add x7, x2, #1024
  mov x6, x2
  ext v19.16b, v0.16b, v0.16b, #8
  orr v0.16b, v0.16b, v19.16b
  cmtst v18.2d, v0.2d, v0.2d
  ushr v13.2d, v18.2d, #63
  umov x3, v13.d[0]
  bl fastpq_dsa_plain_head_wide
  mov x6, x0
  mov x7, x2
  bl fastpq_dsa_forward_tail_wide
  mov x0, x3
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
FASTP_END fastpq_dsa_z_ntt65_wide

FASTP_TEXT fastpq_dsa_key_row65_wide
/* A row of t, rounded and packed. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_key_row65_wide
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
  mov x6, x5
  add x9, x2, #1, lsl #12
  mov x7, x2
  mov x8, x3
  add x10, x3, #1, lsl #12
  bl fastpq_dsa_products5_wide
  add x6, x5, #1024
  add x7, x5, #0
  bl fastpq_dsa_row_head_wide
  add x6, x5, #0
  add x7, x5, #1024
  bl fastpq_dsa_row_tail_wide
  mov x6, x0
  mov x7, x1
  mov x8, x4
  mov x9, x5
  bl fastpq_dsa_key_end_wide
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
FASTP_END fastpq_dsa_key_row65_wide

FASTP_TEXT fastpq_dsa_verify_row65_wide
/* A row of w, with c t1 as its last term. For public data. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_verify_row65_wide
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
  ldr x9, [x4, #1024]
  mov x6, x5
  mov x7, x1
  mov x8, x2
  mov x10, x4
  add x3, x3, x9
  mov x9, x3
  bl fastpq_dsa_products6_wide
  add x6, x5, #1024
  add x7, x5, #0
  bl fastpq_dsa_row_head_wide
  add x6, x5, #0
  add x7, x5, #1024
  bl fastpq_dsa_row_tail_wide
  mov x6, x0
  mov x7, x5
  bl fastpq_dsa_verify_end16_wide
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
FASTP_END fastpq_dsa_verify_row65_wide

FASTP_TEXT fastpq_dsa_commit_row65_wide
/* A row of w, its high part packed and its low part kept. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_commit_row65_wide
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
  add x9, x2, #1, lsl #12
  mov x7, x2
  mov x8, x3
  add x10, x3, #1, lsl #12
  bl fastpq_dsa_products5_wide
  add x6, x4, #1024
  add x7, x4, #0
  bl fastpq_dsa_row_head_wide
  add x6, x4, #0
  add x7, x4, #1024
  bl fastpq_dsa_row_tail_wide
  mov x6, x0
  mov x7, x1
  add x8, x4, #0
  bl fastpq_dsa_commit_end16_wide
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
FASTP_END fastpq_dsa_commit_row65_wide

FASTP_TEXT fastpq_dsa_verify_c65_wide
/* The negated NTT of c, followed by the address of the first tail. For public data. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_verify_c65_wide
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
  str x2, [x0, #1024]
  movi v0.2d, #0
  add x1, x3, #1024
  movz x5, #16
  .p2align 4
Lfastpq_dsa_verify_c65_wide_loop1:
  ldr q1, [x4], #16
  ssubl v2.8h, v0.8b, v1.8b
  ssubl2 v1.8h, v0.16b, v1.16b
  sxtl v3.4s, v2.4h
  sxtl2 v2.4s, v2.8h
  sxtl v4.4s, v1.4h
  sxtl2 v1.4s, v1.8h
  stp q3, q2, [x1], #32
  stp q4, q1, [x1], #32
  subs x5, x5, #1
  b.ne Lfastpq_dsa_verify_c65_wide_loop1
  mov x6, x3
  add x7, x3, #1024
  bl fastpq_dsa_plain_head_wide
  mov x6, x0
  mov x7, x3
  bl fastpq_dsa_forward_tail_wide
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
FASTP_END fastpq_dsa_verify_c65_wide

FASTP_TEXT fastpq_dsa_z_ntt87_wide
/* As for a mask, with the check of the norm. For public data. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_z_ntt87_wide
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
  movz w4, #65416
  FASTP_ADR x7, Ldsa_wide_fields20
  movi v0.2d, #0
  FASTP_ADR x5, Ldsa_wide_head
  add x6, x2, #1024
  movk w4, #7, lsl #16
  movz x8, #16
  dup v1.4s, w4
  ldp q2, q3, [x7]
  ldr q4, [x7, #32]
  .p2align 4
Lfastpq_dsa_z_ntt87_wide_loop1:
  ldr q6, [x1]
  tbl v19.16b, {v6.16b}, v2.16b
  ldur q15, [x1, #20]
  ldur q31, [x1, #10]
  tbl v16.16b, {v31.16b}, v2.16b
  ldur q8, [x1, #24]
  add x1, x1, #40
  tbl v7.16b, {v8.16b}, v3.16b
  ldr q26, [x5, #144]
  ushl v24.4s, v19.4s, v4.4s
  ushl v11.4s, v16.4s, v4.4s
  tbl v14.16b, {v15.16b}, v2.16b
  usra v26.4s, v24.4s, #12
  ldr q5, [x5, #144]
  usra v5.4s, v11.4s, #12
  abs v16.4s, v26.4s
  cmge v25.4s, v16.4s, v1.4s
  orr v10.16b, v0.16b, v25.16b
  ushl v18.4s, v14.4s, v4.4s
  ldr q28, [x5, #144]
  ushl v22.4s, v7.4s, v4.4s
  stp q26, q5, [x6], #32
  ldr q21, [x5, #144]
  usra v21.4s, v18.4s, #12
  usra v28.4s, v22.4s, #12
  abs v30.4s, v28.4s
  cmge v24.4s, v30.4s, v1.4s
  abs v30.4s, v21.4s
  abs v31.4s, v5.4s
  cmge v14.4s, v31.4s, v1.4s
  orr v29.16b, v10.16b, v14.16b
  cmge v25.4s, v30.4s, v1.4s
  orr v23.16b, v29.16b, v25.16b
  orr v0.16b, v23.16b, v24.16b
  stp q21, q28, [x6], #32
  subs x8, x8, #1
  b.ne Lfastpq_dsa_z_ntt87_wide_loop1
  add x7, x2, #1024
  mov x6, x2
  ext v19.16b, v0.16b, v0.16b, #8
  orr v0.16b, v0.16b, v19.16b
  cmtst v18.2d, v0.2d, v0.2d
  ushr v13.2d, v18.2d, #63
  umov x3, v13.d[0]
  bl fastpq_dsa_plain_head_wide
  mov x6, x0
  mov x7, x2
  bl fastpq_dsa_forward_tail_wide
  mov x0, x3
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
FASTP_END fastpq_dsa_z_ntt87_wide

FASTP_TEXT fastpq_dsa_key_row87_wide
/* A row of t, rounded and packed. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_key_row87_wide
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
  mov x6, x5
  add x9, x2, #1, lsl #12
  mov x7, x2
  mov x8, x3
  add x10, x3, #1, lsl #12
  add x9, x9, #2048
  add x10, x10, #2048
  bl fastpq_dsa_products7_wide
  add x6, x5, #1024
  add x7, x5, #0
  bl fastpq_dsa_row_head_wide
  add x6, x5, #0
  add x7, x5, #1024
  bl fastpq_dsa_row_tail_wide
  mov x6, x0
  mov x7, x1
  mov x8, x4
  mov x9, x5
  bl fastpq_dsa_key_end_wide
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
FASTP_END fastpq_dsa_key_row87_wide

FASTP_TEXT fastpq_dsa_verify_row87_wide
/* A row of w, with c t1 as its last term. For public data. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_verify_row87_wide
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
  ldr x9, [x4, #1024]
  mov x6, x5
  mov x7, x1
  mov x8, x2
  mov x10, x4
  add x3, x3, x9
  mov x9, x3
  bl fastpq_dsa_products8_wide
  add x6, x5, #1024
  add x7, x5, #0
  bl fastpq_dsa_row_head_wide
  add x6, x5, #0
  add x7, x5, #1024
  bl fastpq_dsa_row_tail_wide
  mov x6, x0
  mov x7, x5
  bl fastpq_dsa_verify_end16_wide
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
FASTP_END fastpq_dsa_verify_row87_wide

FASTP_TEXT fastpq_dsa_commit_row87_wide
/* A row of w, its high part packed and its low part kept. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_commit_row87_wide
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
  add x9, x2, #1, lsl #12
  mov x7, x2
  mov x8, x3
  add x10, x3, #1, lsl #12
  add x9, x9, #2048
  add x10, x10, #2048
  bl fastpq_dsa_products7_wide
  add x6, x4, #1024
  add x7, x4, #0
  bl fastpq_dsa_row_head_wide
  add x6, x4, #0
  add x7, x4, #1024
  bl fastpq_dsa_row_tail_wide
  mov x6, x0
  mov x7, x1
  add x8, x4, #0
  bl fastpq_dsa_commit_end16_wide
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
FASTP_END fastpq_dsa_commit_row87_wide

FASTP_TEXT fastpq_dsa_verify_c87_wide
/* The negated NTT of c, followed by the address of the first tail. For public data. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_verify_c87_wide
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
  str x2, [x0, #1024]
  movi v0.2d, #0
  add x1, x3, #1024
  movz x5, #16
  .p2align 4
Lfastpq_dsa_verify_c87_wide_loop1:
  ldr q1, [x4], #16
  ssubl v2.8h, v0.8b, v1.8b
  ssubl2 v1.8h, v0.16b, v1.16b
  sxtl v3.4s, v2.4h
  sxtl2 v2.4s, v2.8h
  sxtl v4.4s, v1.4h
  sxtl2 v1.4s, v1.8h
  stp q3, q2, [x1], #32
  stp q4, q1, [x1], #32
  subs x5, x5, #1
  b.ne Lfastpq_dsa_verify_c87_wide_loop1
  mov x6, x3
  add x7, x3, #1024
  bl fastpq_dsa_plain_head_wide
  mov x6, x0
  mov x7, x3
  bl fastpq_dsa_forward_tail_wide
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
FASTP_END fastpq_dsa_verify_c87_wide

FASTP_RODATA dsa_wide
  .p2align 6, 0
Ldsa_wide_squeeze40:
  .byte 0x0, 0x1, 0x2, 0x3, 0x4, 0x8, 0x9, 0xa, 0xb, 0xc, 0x10, 0x11, 0x12, 0x13, 0x14, 0x18, 0x9, 0xa, 0xb, 0xc, 0x10, 0x11, 0x12, 0x13, 0x14, 0x18, 0x19, 0x1a, 0x1b, 0x1c, 0x20, 0x21, 0x2, 0x3, 0x4, 0x8, 0x9, 0xa, 0xb, 0xc, 0x10, 0x11, 0x12, 0x13, 0x14, 0x18, 0x19, 0x1a, 0xb, 0xc, 0x10, 0x11, 0x12, 0x13, 0x14, 0x18, 0x19, 0x1a, 0x1b, 0x1c, 0x20, 0x21, 0x22, 0x23
  .byte 0x4, 0x8, 0x9, 0xa, 0xb, 0xc, 0x10, 0x11, 0x12, 0x13, 0x14, 0x18, 0x19, 0x1a, 0x1b, 0x1c
  .p2align 6, 0
Ldsa_wide_squeeze52:
  .byte 0x0, 0x1, 0x2, 0x3, 0x4, 0x5, 0x6, 0x9, 0xa, 0xb, 0xc, 0xd, 0xe, 0x10, 0x11, 0x12, 0x3, 0x4, 0x5, 0x6, 0x9, 0xa, 0xb, 0xc, 0xd, 0xe, 0x10, 0x11, 0x12, 0x13, 0x14, 0x15, 0x6, 0x9, 0xa, 0xb, 0xc, 0xd, 0xe, 0x10, 0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x19, 0x1a, 0xb, 0xc, 0xd, 0xe, 0x10, 0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x19, 0x1a, 0x1b, 0x1c, 0x1d
  .byte 0xe, 0x10, 0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x19, 0x1a, 0x1b, 0x1c, 0x1d, 0x1e, 0x20, 0x21, 0x2, 0x3, 0x4, 0x5, 0x6, 0x9, 0xa, 0xb, 0xc, 0xd, 0xe, 0x10, 0x11, 0x12, 0x13, 0x14, 0x5, 0x6, 0x9, 0xa, 0xb, 0xc, 0xd, 0xe, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x8, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff
  .byte 0xff, 0xff, 0xff, 0x8, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x8, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x18, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x18, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x18, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff
  .byte 0xff, 0xff, 0xff, 0xff, 0x8, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x8, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff
  .p2align 6, 0
Ldsa_wide_up20:
  .long 0xc, 0x0, 0xc, 0x0
  .p2align 6, 0
Ldsa_wide_down20:
  .quad 0xfffffffffffffff4, 0xfffffffffffffff4
  .p2align 6, 0
Ldsa_wide_up26:
  .long 0x6, 0x0, 0x6, 0x0
  .p2align 6, 0
Ldsa_wide_down26:
  .quad 0xfffffffffffffffa, 0xfffffffffffffffe
  .p2align 6, 0
Ldsa_wide_head:
  .long 0x7fe001, 0x0, 0xffc97e01, 0xc9705d85, 0x397567, 0x3983c77f, 0x396569, 0x3973c57e, 0xffcf262a, 0xcf19f0de, 0xffd3ff72, 0xd3f46f74, 0xffd00032, 0xcff42f6c, 0xffcf266a, 0xcf1a30ee
  .long 0xfff6d1ad, 0xf6cf60eb, 0x360dd5, 0x361b5b6b, 0x28edb0, 0x28f7eda9, 0x207fe4, 0x208805c0, 0x397283, 0x3980e2c6, 0xfff0a949, 0xf0a5727b, 0x88192, 0x883b2dc, 0xffed5dc7, 0xed591d6d
  .long 0xfffe0000, 0xfffe0000, 0xfffe0000, 0xfffe0000, 0xfff80000, 0xfff80000, 0xfff80000, 0xfff80000
  .p2align 6, 0
Ldsa_wide_fields10:
  .byte 0x0, 0x1, 0xff, 0xff, 0x1, 0x2, 0xff, 0xff, 0x2, 0x3, 0xff, 0xff, 0x3, 0x4, 0xff, 0xff, 0x3, 0x4, 0xff, 0xff, 0x4, 0x5, 0xff, 0xff, 0x5, 0x6, 0xff, 0xff, 0x6, 0x7, 0xff, 0xff, 0xd, 0x0, 0x0, 0x0, 0xb, 0x0, 0x0, 0x0, 0x9, 0x0, 0x0, 0x0, 0x7, 0x0, 0x0, 0x0
  .p2align 6, 0
Ldsa_wide_tail:
  .long 0xffcc9293, 0xcc85b4d4, 0x0, 0x0, 0x36f72a, 0x3704eacd, 0x30911e, 0x309d44f0, 0x2ee3f1, 0x2ee3f1, 0x137eb9, 0x137eb9, 0x2eefac8d, 0x2eefac8d, 0x138399bf, 0x138399bf
  .long 0xffd7c92f, 0xffd7c92f, 0x3ac6ef, 0x3ac6ef, 0xd7bf1f18, 0xd7bf1f18, 0x3ad5a3f3, 0x3ad5a3f3, 0x6d9, 0xffe277c4, 0xffd76b3b, 0xffe9c8ee, 0x6dab7, 0xe2706053, 0xd7611396, 0xe9c35f04
  .long 0x289838, 0xffe4d5fd, 0xffff18f4, 0x2a4e78, 0x28a26047, 0xe4cf3103, 0xff18ba30, 0x2a590def, 0xffc200b3, 0xc1f12fc8, 0x0, 0x0, 0x29d13f, 0x29dbb59a, 0xffc94672, 0xc938c09e
  .long 0x3fd54c, 0x3fd54c, 0xffced2e9, 0xffced2e9, 0x3fe544d1, 0x3fe544d1, 0xcec69b09, 0xcec69b09, 0xffd05ee0, 0xffd05ee0, 0xfffbd174, 0xfffbd174, 0xd052f51d, 0xd052f51d, 0xfbd06822, 0xfbd06822
  .long 0x120a23, 0x154a8, 0x9b7ff, 0xffc37e86, 0x120ea686, 0x154fd3d, 0x9ba6d88, 0xc36f6252, 0xffc39ff7, 0xffdcf5b3, 0xffcde04d, 0xffc748ae, 0xc390dbb0, 0xdcecee82, 0xcdd3c255, 0xc73a7d11
  .long 0x28a3d2, 0x28adfd2e, 0x0, 0x0, 0xffd0885e, 0xd07c7d7e, 0x2010a2, 0x2018a7ea, 0x2648b4, 0x2648b4, 0x1ef256, 0x1ef256, 0x26524845, 0x26524845, 0x1efa1447, 0x1efa1447
  .long 0x1d90a2, 0x1d90a2, 0xffc5c6d3, 0xffc5c6d3, 0x1d9807c7, 0x1d9807c7, 0xc5b84185, 0xc5b84185, 0xffff935c, 0xc8d0d, 0xf66d5, 0xffda8d7f, 0xff9340d1, 0xc9030f3, 0xf6aaf8d, 0xda842053
  .long 0xffe1cb97, 0x185d96, 0xffc39f30, 0xffc6a297, 0xe1c4083f, 0x1863aebb, 0xc390147e, 0xc6943c82, 0xffe67289, 0xe66c243c, 0x0, 0x0, 0x3887f7, 0x38961c16, 0x11b2c3, 0x11b730a9
  .long 0x2ae59b, 0x2ae59b, 0xffd2789b, 0xffd2789b, 0x2af056c0, 0x2af056c0, 0xd26d36a9, 0xd26d36a9, 0xffef11f4, 0xffef11f4, 0x3f7288, 0x3f7288, 0xef0db790, 0xef0db790, 0x3f82681b, 0x3f82681b
  .long 0xffe6495f, 0xffcbf578, 0x28de06, 0xffc67d8c, 0xe642efef, 0xcbe87285, 0x28e83fbe, 0xc66f283d, 0xffc9d0e2, 0x9b434, 0xfffc2db2, 0xffda88af, 0xc9c35341, 0x9b6a195, 0xfc2cbd37, 0xda7f4f1f
  .long 0xffca38a6, 0xca2b3138, 0x0, 0x0, 0x603a4, 0x605253d, 0xe2bed, 0xe2f78c2, 0x175102, 0x175102, 0x75d59, 0x75d59, 0x1756d787, 0x1756d787, 0x75f30bd, 0x75f30bd
  .long 0x1187ba, 0x1187ba, 0xffd2cca8, 0xffd2cca8, 0x118c1ce4, 0x118c1ce4, 0xd2c158b1, 0xd2c158b1, 0xffc0bba8, 0xffe4f3d4, 0x21762a, 0xffe5a590, 0xc0abd374, 0xe4ed0f7a, 0x217e895f, 0xe59ef7f3
  .long 0x246e39, 0xffc8e39a, 0xfffbe758, 0xffcf7858, 0x2477568d, 0xc8d5cfe2, 0xfbe6519d, 0xcf6c336e, 0xfff96033, 0xf95e8ab0, 0x0, 0x0, 0x10b72c, 0x10bb5ab5, 0xffca7f34, 0xca71d0df
  .long 0xfff75e9d, 0xfff75e9d, 0x296d8, 0x296d8, 0xf75c742e, 0xf75c742e, 0x2977dda, 0x2977dda, 0x2592ec, 0x2592ec, 0xffcd1f11, 0xffcd1f11, 0x259c52c9, 0x259c52c9, 0xcd1255fb, 0xcd1255fb
  .long 0x392db2, 0x230923, 0x12eb67, 0xffc56df1, 0x393c008e, 0x2311e734, 0x12f022e3, 0xc55f4948, 0x30c31c, 0x285424, 0x13232e, 0xffffcf7f, 0x30cf4f72, 0x285e3b3e, 0x1327f7d8, 0xffcf72dd
  .long 0xa52ee, 0xa55834c, 0x0, 0x0, 0x1f9d15, 0x1fa4fe00, 0xffc2acd3, 0xc29d7ad9, 0xffc06ce7, 0xffc06ce7, 0xffcac581, 0xffcac581, 0xc05cfebf, 0xc05cfebf, 0xcab82f76, 0xcab82f76
  .long 0x1e54e6, 0x1e54e6, 0xffcf36c0, 0xffcf36c0, 0x1e5c7ce2, 0x1e5c7ce2, 0xcf2a8b04, 0xcf2a8b04, 0x2dbfcb, 0x22a0b, 0xfffea32b, 0x26587a, 0x2dcb3d74, 0x22a95a1, 0xfea2d3b8, 0x26621238
  .long 0xffeb5374, 0x95b76, 0xffec01cb, 0xffde261d, 0xeb4e47bb, 0x95dcd61, 0xebfcca5b, 0xde1da4ad, 0xffeb9d80, 0xeb986642, 0x0, 0x0, 0x3177f4, 0x318454b2, 0x20e612, 0x20ee4d51
  .long 0x1a7e79, 0x1a7e79, 0x3978f, 0x3978f, 0x1a851a11, 0x1a851a11, 0x3987516, 0x3987516, 0xffce6816, 0xffce6816, 0x31b859, 0x31b859, 0xce5bad4f, 0xce5bad4f, 0x31c4c9cf, 0x31c4c9cf
  .long 0xfff9000c, 0xffe2ac36, 0x3da604, 0xffcb053b, 0xf8fe4ba1, 0xe2a4df73, 0x3db570e1, 0xcaf7f968, 0x1f1d68, 0xffe350ba, 0xfff381b7, 0xffdec06b, 0x1f25310e, 0xe3498c9d, 0xf37e96bf, 0xdeb81949
  .long 0xffcebf1c, 0xceb2c915, 0x0, 0x0, 0x341c1d, 0x342926e1, 0x1ad873, 0x1adf2a95, 0xffd8a4cb, 0xffd8a4cb, 0x1b4827, 0x1b4827, 0xd89af20b, 0xd89af20b, 0x1b4efa88, 0x1b4efa88
  .long 0xffdb83cf, 0xffdb83cf, 0xffdd9879, 0xffdd9879, 0xdb7aadf5, 0xdb7aadf5, 0xdd8fdd3c, 0xdd8fdd3c, 0xffe73ac6, 0x201fc6, 0xffdbc4fe, 0xffe0f771, 0xe7349356, 0x2027cfb4, 0xdbbbed44, 0xe0efad29
  .long 0x8f201, 0xffee0023, 0x80e6d, 0xffd6238d, 0x8f43dfe, 0xedfba20d, 0x810710c, 0xd6191399, 0x1a2877, 0x1a2f028c, 0x0, 0x0, 0xfff38680, 0xf38360f1, 0xffc9753e, 0xc9679853
  .long 0x35225e, 0x35225e, 0xffc02c7d, 0xffc02c7d, 0x352fa980, 0x352fa980, 0xc01c84a1, 0xc01c84a1, 0xffec29d0, 0xffec29d0, 0xffdbf531, 0xffdbf531, 0xec24d95e, 0xec24d95e, 0xdbec2c53, 0xdbec2c53
  .long 0xffe97687, 0x1e6d3e, 0x2603bd, 0xffeabdf9, 0xe970e366, 0x1e74dafa, 0x260d4004, 0xeab8a754, 0x7c017, 0xffeddfd3, 0xfff4f0bc, 0xffe401e2, 0x7c20772, 0xeddb49f7, 0xf4edf794, 0xe3fae0f0
  .long 0x2571df, 0x257b3d84, 0x0, 0x0, 0x3952f6, 0x39614de1, 0xffe27649, 0xe26ee4f4, 0xffebe4d2, 0xffebe4d2, 0x258ecb, 0x258ecb, 0xebdfca1b, 0xebdfca1b, 0x259830c1, 0x259830c1
  .long 0x2e534c, 0x2e534c, 0x97a6c, 0x97a6c, 0x2e5ee35c, 0x2e5ee35c, 0x97ccb20, 0x97ccb20, 0xffd1b572, 0xfffad60c, 0x2867ba, 0x2decd4, 0xd1a9dcd4, 0xfad4c13b, 0x2871d625, 0x2df851b8
  .long 0xffd8218b, 0x3f4cf5, 0xb7009, 0xffc29e22, 0xd8179134, 0x3f5ccbb4, 0xb72e5a3, 0xc28ec62c, 0x1649ee, 0x164f81b4, 0x0, 0x0, 0xffe5cd04, 0xe5c675d2, 0xffc3ba1b, 0xc3ab063a
  .long 0x3b8820, 0x3b8820, 0xffed485b, 0xffed485b, 0x3b97054a, 0x3b97054a, 0xed43ac10, 0xed43ac10, 0x2ca4f8, 0x2ca4f8, 0x337caa, 0x337caa, 0x2cb023b0, 0x2cb023b0, 0x33898bfc, 0x33898bfc
  .long 0x3cbd37, 0x273333, 0xffe75956, 0x1a4b5d, 0x3ccc69a1, 0x273d01f2, 0xe7532afc, 0x1a51f148, 0x196926, 0x1ef206, 0x11c14e, 0xffcc96c7, 0x196f81ae, 0x1ef9c433, 0x11c5bf4c, 0xcc89e9e1
  .long 0xfff631bc, 0xf62f47e6, 0x0, 0x0, 0xffd3ca5e, 0xd3bf4e2c, 0x30b622, 0x30c25233, 0x14b2a0, 0x14b2a0, 0xffd5a535, 0xffd5a535, 0x14b7cdca, 0x14b7cdca, 0xd59a9bfc, 0xd59a9bfc
  .long 0x28f186, 0x28f186, 0xffd5995c, 0xffd5995c, 0x28fbc49f, 0x28fbc49f, 0xd58ec005, 0xd58ec005, 0x3cf42f, 0xffffd199, 0xffeb166b, 0x2e1669, 0x3d036f62, 0xffd18d64, 0xeb112f76, 0x2e21f120
  .long 0x3352d6, 0x34760, 0x85260, 0xfff43e77, 0x335fad85, 0x3483206, 0x854750d, 0xf43b85f9, 0xffc94bb6, 0xc93e05ef, 0x0, 0x0, 0x87f38, 0x8815845, 0x3b0e6d, 0x3b1d33d7
  .long 0xffcb166f, 0xffcb166f, 0x234a86, 0x234a86, 0xcb0931b6, 0xcb0931b6, 0x23535a90, 0x23535a90, 0xfff60825, 0xfff60825, 0xfff8fe65, 0xfff8fe65, 0xf605a67e, 0xf605a67e, 0xf8fca437, 0xf8fca437
  .long 0x2f6316, 0xffef2a10, 0x7c0f1, 0xfff78d0a, 0x2f6ef15d, 0xef25d998, 0x7c2e1a9, 0xf78aeccc, 0xd1ff0, 0x345824, 0x223d4, 0xffe8e558, 0xd2338b4, 0x34653ce6, 0x2245d13, 0xe8df9012
  .long 0x2af697, 0x2b015700, 0x0, 0x0, 0x2c83da, 0x2c8efd66, 0x1c496e, 0x1c5081e8, 0x5528c, 0x5528c, 0xfffaff58, 0xfffaff58, 0x553e0ee, 0x553e0ee, 0xfafe1790, 0xfafe1790
  .long 0xf6e17, 0xf6e17, 0xffdc13d9, 0xffdc13d9, 0xf71f35e, 0xf71f35e, 0xdc0adbff, 0xdc0adbff, 0xffdea884, 0x2faa32, 0x23fc65, 0xffde8941, 0xdea02c4e, 0x2fb61f28, 0x24056611, 0xde80e17b
  .long 0xffd200ec, 0xffe5cdb2, 0x2ca5e6, 0xfffa01fd, 0xd1f569b7, 0xe5c723fd, 0x2cb111eb, 0xfa007d2b, 0x22d8d5, 0x22e18d1e, 0x0, 0x0, 0x330e2b, 0x331af156, 0x1c5b70, 0x1c628869
  .long 0xffc5bb7d, 0xffc5bb7d, 0xffe2ab33, 0xffe2ab33, 0xc5ace8af, 0xc5ace8af, 0xe2a3dc32, 0xe2a3dc32, 0xffdddeca, 0xffdddeca, 0x1a9e7b, 0x1a9e7b, 0xddd63fd4, 0xddd63fd4, 0x1aa52414, 0x1aa52414
  .long 0xfffb6063, 0x35e1dd, 0xffc35aab, 0xffc66add, 0xfb5f3ad8, 0x35ef586a, 0xc34b7e59, 0xc65c7490, 0x1cfe14, 0xfff411cd, 0x10170e, 0xfff4d6d6, 0x1d05551b, 0xf40ed0cc, 0x101b14a5, 0xf4d40b19
  .p2align 6, 0
Ldsa_wide_cyclic:
  .long 0x7fe001, 0x0, 0x3681ff, 0x368fa27b, 0xffc69a97, 0xc68c3a82, 0xffc68a99, 0xc67c3881, 0x30d996, 0x30e5cf12, 0x2c008e, 0x2c0b908c, 0x2fffce, 0x300bd094, 0x30d9d6, 0x30e60f22
  .p2align 6, 0
Ldsa_wide_twist:
  .long 0x1, 0x12a239, 0x30d996, 0xffdf801c, 0x100, 0x12a6e293, 0x30e5cf12, 0xdf77fa40, 0x1, 0xffdd272b, 0x12a239, 0x146280, 0x100, 0xdd1e72e2, 0x12a6e293, 0x146799be
  .long 0x3681ff, 0xffd50969, 0xfff77e6e, 0xfff5ad12, 0x368fa27b, 0xd4fea900, 0xf77c4d24, 0xf5aa7cb4, 0x1, 0xffe3a490, 0xffdd272b, 0xffdf19ee, 0x100, 0xe39d7797, 0xdd1e72e2, 0xdf11b2af
  .long 0xffc69a97, 0xffe3b692, 0x36b44a, 0x3d532d, 0xc68c3a82, 0xe3af7e18, 0x36c1fa11, 0x3d628527, 0x3681ff, 0xffccf1d5, 0xffd50969, 0xffce880c, 0x368fa27b, 0xcce50eaa, 0xd4fea900, 0xce7bab4e
  .long 0xffc68a99, 0xffd37c26, 0x9ce44, 0xffe062eb, 0xc67c3881, 0xd371029a, 0x9d0b81a, 0xe05b0200, 0x1, 0xffe56185, 0xffe3a490, 0xffce47a7, 0x100, 0xe55adbec, 0xe39d7797, 0xce3b3631
  .long 0x30d996, 0x23ec27, 0xffc4f193, 0x30c940, 0x30e5cf12, 0x23f52401, 0xc4e2cc29, 0x30d574fc, 0xffc69a97, 0x1d54cd, 0xffe3b692, 0xfffc6871, 0xc68c3a82, 0x1d5c23ce, 0xe3af7e18, 0xfc678aea
  .long 0x2c008e, 0x500a8, 0xffcf49de, 0x353a7f, 0x2c0b908c, 0x501e870, 0xcf3dadcd, 0x3547d08a, 0x3681ff, 0x222136, 0xffccf1d5, 0x3197ea, 0x368fa27b, 0x2229c02c, 0xcce50eaa, 0x31a452b1
  .long 0x2fffce, 0xfff091e9, 0xfff780c8, 0xffe1ab1a, 0x300bd094, 0xf08e0ca2, 0xf77ea7bb, 0xe1a3831e, 0xffc68a99, 0x3a4483, 0xffd37c26, 0xffe58187, 0xc67c3881, 0x3a531751, 0xd371029a, 0xe57ae5ef
  .long 0x30d9d6, 0xfffaad74, 0x2c35a2, 0x3f9319, 0x30e60f22, 0xfaac1f12, 0x2c40b1d4, 0x3fa30141, 0xffff8020, 0xffeb1069, 0x3d5602, 0x3593e0, 0xff800001, 0xeb0b2bf5, 0x3d655adc, 0x35a147e7
  .long 0xffe399c2, 0xfffe865e, 0x327a62, 0xe9e3a, 0xe392a6e3, 0xfe85ff83, 0x3287035c, 0xea1e25b, 0x35239a, 0xffeebdf5, 0xffeca8cc, 0x1dad9b, 0x3530e5cf, 0xeeb9a38b, 0xeca3f524, 0x1db50807
  .long 0xfff1e300, 0x209957, 0x2e1ee7, 0x3cca68, 0xf1df77fa, 0x20a17f1f, 0x2e2a7140, 0x3cd99dee, 0x34397b, 0xffe6924e, 0x1996f5, 0xffdd256f, 0x34468c3b, 0xe68bf12f, 0x199d5c24, 0xdd1cb673
  .long 0x248637, 0xffd923f2, 0xffc2ebf5, 0x3ae7e5, 0x248f5a8e, 0xd91a38dc, 0xc2dcaca5, 0x3af6a233, 0x391dc1, 0xffee4e7e, 0x2bfa01, 0x1b1694, 0x392c0b91, 0xee4a10a8, 0x2c0501e8, 0x1b1d5b21
  .long 0xffea4f52, 0x18ca16, 0x1aa3bb, 0x57c76, 0xea49e4a5, 0x18d049e1, 0x1aaa6564, 0x57dd56a, 0xb662, 0x6ee29, 0xffe528e1, 0xffdb959e, 0xb68fa2, 0x6efe4eb, 0xe52229c0, 0xdb8c8169
  .long 0xffc9053e, 0xfff2d69a, 0x128558, 0xffe59a9e, 0xc8f77c4d, 0xf2d34eee, 0x1289fa5a, 0xe5940336, 0x1929c0, 0xffd5c745, 0xb6db2, 0x1c1da, 0x19300bd1, 0xd5bcb482, 0xb708e0d, 0x1c24a8f
  .long 0xffd7e112, 0x324f64, 0xffc2e64e, 0x157bfd, 0xd7d70812, 0x325bfa9a, 0xc2d7043b, 0x15815d2c, 0x3339ab, 0x9e082, 0x3eaaa5, 0x33d3e3, 0x33467c39, 0x9e2faab, 0x3eba5317, 0x33e0dacf
  .long 0xffc1562d, 0xfff6307f, 0x37a70a, 0x3a062d, 0xc1467f1d, 0xf62e0a96, 0x37b4f6ce, 0x3a14b1b8, 0x152b9a, 0x317840, 0xffc6092d, 0x60580, 0x1530e60f, 0x3184a0c5, 0xc5faac1f, 0x60701b4
  .long 0xffd6938e, 0xffc230d7, 0xffcff74d, 0xffe558e0, 0xd689309f, 0xc2215fd4, 0xcfeb4832, 0xe55234c3, 0xffc69a97, 0xf56b7, 0x2c008e, 0xffc9f22b, 0xc68c3a82, 0xf5a8d85, 0x2c0b908c, 0xc9e4a495
  .long 0x30d996, 0xffe9b612, 0xffdf801c, 0x198d77, 0x30e5cf12, 0xe9b07e4c, 0xdf77fa40, 0x1993dbc4, 0x2fffce, 0xffda8e21, 0xffd71250, 0xffd75c2e, 0x300bd094, 0xda84c27c, 0xd7081257, 0xd75202d2
  .long 0x12a239, 0x3c45e5, 0x146280, 0xffee4d3d, 0x12a6e293, 0x3c54f9c6, 0x146799be, 0xee48cf57, 0xf56b7, 0x1d89b7, 0x69fcd, 0xffdfef5e, 0xf5a8d85, 0x1d911b0c, 0x6a17550, 0xdfe75816
  .long 0xfff77e6e, 0x1a32fc, 0xfff5ad12, 0xffc77809, 0xf77c4d24, 0x1a398a2e, 0xf5aa7cb4, 0xc769e3ea, 0xffc68d7d, 0xffc6ad0a, 0x35c75a, 0x2f77a2, 0xc67f1d3a, 0xc69eb21f, 0x35d4cec8, 0x2f838282
  .long 0xffdd272b, 0xffcc8356, 0xffdf19ee, 0xffc08d78, 0xdd1e72e2, 0xcc767404, 0xdf11b2af, 0xc07d97e5, 0xffe9b612, 0xfff68594, 0x3580cc, 0x3a392d, 0xe9b07e4c, 0xf68334e0, 0x358e2f21, 0x3a47be7b
  .long 0x36b44a, 0x12b7a5, 0x3d532d, 0x2d8765, 0x36c1fa11, 0x12bc53f0, 0x3d628527, 0x2d92c957, 0xffe5d789, 0xffda7135, 0xfff1d413, 0xffe10daa, 0xe5d0fd74, 0xda67cf3f, 0xf1d0873e, 0xe105ebb9
  .long 0xffd50969, 0xffd35b08, 0xffce880c, 0x10ee0c, 0xd4fea900, 0xd34fdc50, 0xce7bab4e, 0x10f24870, 0xffda8e21, 0xffd1acb4, 0xffef48d4, 0xffe26f5e, 0xda84c27c, 0xd1a11ca4, 0xef44a54b, 0xe267f839
  .long 0x9ce44, 0xffc477e0, 0xffe062eb, 0xffd51a65, 0x9d0b81a, 0xc468fab6, 0xe05b0200, 0xd50fa940, 0x3140e4, 0x141b2e, 0xfff9fc5c, 0xffd9b74c, 0x314d36eb, 0x142035e5, 0xf9fadac3, 0xd9adb7bb
  .long 0x37d5a5, 0xffe3ba89, 0x2c4328, 0xffd7af97, 0x37e39d78, 0xe3b37616, 0x2c4e3b36, 0xd7a580b1, 0xdb8e6, 0x113922, 0x8b0c1, 0xffcbc67d, 0xdbc54fa, 0x113d713a, 0x8b2edaa, 0xcbb96bc3
  .long 0x363752, 0x2e5a15, 0xffe038c9, 0xffc64802, 0x3644e2cc, 0x2e65ae0f, 0xe030d575, 0xc63990d8, 0x1f2ecb, 0xffe9d793, 0xffd43833, 0x3f9593, 0x1f369868, 0xe9d207ae, 0xd42d3ea7, 0x3fa57be0
  .long 0x36d5f7, 0x2e04e, 0xffc78a88, 0x19efcc, 0x36e3af7e, 0x2e1063c, 0xc77c678b, 0x19f6495e, 0x24946a, 0xfffa4213, 0xffec0269, 0xffcaf4e2, 0x249d911b, 0xfa40a334, 0xebfd6882, 0xcae79c51
  .long 0x10cb0a, 0x19526d, 0xffc0c51a, 0x3c250b, 0x10cf3dae, 0x1958c2fe, 0xc0b547d1, 0x3c34178d, 0x3956c8, 0x603aa, 0x2c6d83, 0x671d3, 0x396520d5, 0x6052b3f, 0x2c78a0cf, 0x6736fcf
  .long 0x154792, 0x26e47f, 0xb2ed8, 0xffd90d92, 0x154ce50f, 0x26ee3a41, 0xb31a453, 0xd903d343, 0x219b3, 0x47370, 0xfff5dced, 0x183661, 0x21a398a, 0x4748d1a, 0xf5da63ad, 0x183c6fec
  .long 0x1bf081, 0x2b0de7, 0xfff2e4eb, 0x2d662, 0x1bf77ea8, 0x2b18acd5, 0xf2e1a383, 0x2d717c0, 0xffc01c79, 0xffdce058, 0xffdcf738, 0xffea75f9, 0xc00c7c9f, 0xdcd78e2a, 0xdcee73e3, 0xea709550
  .long 0xffecd83c, 0x12e1d7, 0x3c5662, 0xfff139ef, 0xecd37103, 0x12e6907e, 0x3c657ae6, 0xf1363cad, 0xfffac7ed, 0xffc5b67e, 0xffce9501, 0xffcbab54, 0xfac69eb2, 0xc5a7e86f, 0xce88a38c, 0xcb9e3bf8
  .long 0x2f2076, 0x1b3c63, 0xfff3c2b3, 0x2f8dd7, 0x2f2c40b2, 0x1b433396, 0xf3bfa301, 0x2f99bd10, 0xe4844, 0x39200b, 0xe86f, 0x2df4ed, 0xe4bd6d9, 0x392e5623, 0xe8a928, 0x2e006cbf
  .long 0x3681ff, 0xfff77e6e, 0x2fffce, 0xffd71250, 0x368fa27b, 0xf77c4d24, 0x300bd094, 0xd7081257, 0xffc69a97, 0x36b44a, 0xf56b7, 0x69fcd, 0xc68c3a82, 0x36c1fa11, 0xf5a8d85, 0x6a17550
  .long 0xffc68a99, 0x9ce44, 0xffc68d7d, 0x35c75a, 0xc67c3881, 0x9d0b81a, 0xc67f1d3a, 0x35d4cec8, 0x30d996, 0xffc4f193, 0xffe9b612, 0x3580cc, 0x30e5cf12, 0xc4e2cc29, 0xe9b07e4c, 0x358e2f21
  .long 0x2c008e, 0xffcf49de, 0xffe5d789, 0xfff1d413, 0x2c0b908c, 0xcf3dadcd, 0xe5d0fd74, 0xf1d0873e, 0x2fffce, 0xfff780c8, 0xffda8e21, 0xffef48d4, 0x300bd094, 0xf77ea7bb, 0xda84c27c, 0xef44a54b
  .long 0x30d9d6, 0x2c35a2, 0x3140e4, 0xfff9fc5c, 0x30e60f22, 0x2c40b1d4, 0x314d36eb, 0xf9fadac3, 0x12a239, 0x7019b, 0x3c45e5, 0x32e0ef, 0x12a6e293, 0x7035bc9, 0x3c54f9c6, 0x32edaa05
  .long 0xffdf801c, 0x2a66a4, 0x368ac2, 0x2d3358, 0xdf77fa40, 0x2a713ffb, 0x369867ad, 0x2d3ea74f, 0xf56b7, 0xffdcb57a, 0x1d89b7, 0xfffd6928, 0xf5a8d85, 0xdcaca570, 0x1d911b0c, 0xfd688226
  .long 0xffc9f22b, 0x2a5acb, 0xffe5278d, 0xfff8a2a7, 0xc9e4a495, 0x2a656404, 0xe520d56b, 0xf8a0cf43, 0xfff77e6e, 0x9f7db, 0x1a32fc, 0xffda6d14, 0xf77c4d24, 0x9fa5982, 0x1a398a2e, 0xda63ad37
  .long 0xffd71250, 0xffd70e7a, 0xc7980, 0xffee7846, 0xd7081257, 0xd7043b61, 0xc7c9f0f, 0xee73e31c, 0xffc68d7d, 0x34e991, 0xffc6ad0a, 0x8a163, 0xc67f1d3a, 0x34f6ce4a, 0xc69eb21f, 0x8a38bd2
  .long 0x92e53, 0xffeb4d60, 0xffcbe3e3, 0xffe8aefe, 0x9309f15, 0xeb483236, 0xcbd6d91f, 0xe8a92879, 0xffea6287, 0x2c0c1b, 0xffd4d743, 0x3f7051, 0xea5d1e73, 0x2c172070, 0xd4cc7674, 0x3f80308d
  .long 0xffc02462, 0x3b7ce2, 0x189deb, 0x2c2588, 0xc014679a, 0x3b8bc47a, 0x18a413d4, 0x2c3093cd, 0xfff6ebf6, 0x50733, 0x35e906, 0xfff8bc72, 0xf6e9b07e, 0x5087513, 0x35f68335, 0xf8baa0b7
  .long 0xffc4a86d, 0x3444ca, 0x3c9348, 0xffc8285a, 0xc49993dc, 0x3451de0f, 0x3ca27023, 0xc81a6108, 0xffdb3ff4, 0x11c728, 0x2d8758, 0x11d32c, 0xdb36c1fa, 0x11cb9ac3, 0x2d92bc54, 0x11d7a1c5
  .long 0x198040, 0x2ff0b9, 0x3eb034, 0xffcd43dc, 0x1986a175, 0x2ffcb7ce, 0x3ebfe37b, 0xcd372a30, 0x3b56f8, 0x80ed6, 0xffe56111, 0x115897, 0x3b65d0fd, 0x810da26, 0xe55a67cf, 0x115cee19
  .long 0xffd9c79f, 0xffcc8d0e, 0x135fd8, 0xffea208c, 0xd9be0ed0, 0xcc802e73, 0x1364b105, 0xea1b12f1, 0xffcb6229, 0xffea035c, 0xfffbd45b, 0x16e71d, 0xcb54fea9, 0xe9fddba3, 0xfbd34fdc, 0x16ecd808
  .long 0xfff6f7ed, 0x2febae, 0xffe819d6, 0x2bf919, 0xf6f5aa7d, 0x2ff7ab8b, 0xe813db27, 0x2c0419ae, 0xffef5eae, 0xfff87a1f, 0x25c82d, 0x336035, 0xef5a84c2, 0xf8783d1e, 0x25d1a11d, 0x336d0fdd
  .long 0xffe8dd1c, 0x35878a, 0xffe7aa9c, 0x14d94a, 0xe8d75203, 0x3594eed1, 0xe7a48552, 0x14de8177, 0xffde124e, 0xfff7f4e0, 0xfc078, 0xdcbbd, 0xde09d0b8, 0xf7f2dcc7, 0xfc468fb, 0xdcf30b1
  .long 0xffd34107, 0xffead1ed, 0x2ebf1e, 0x1c5472, 0xd335d4cf, 0xeacca052, 0x2ecad056, 0x1c5b88a9, 0xe2dc1, 0xacddd, 0xffe919db, 0xffd8d092, 0xe314d37, 0xad0910f, 0xe9142036, 0xd8c6c3ff
  .long 0xffc9c10d, 0x173d2c, 0xffe5adfb, 0xffd44a44, 0xc9b37a4b, 0x1742fc91, 0xe5a7650e, 0xd43f542d, 0xffc68a99, 0xffc68d7d, 0x30d9d6, 0x92e53, 0xc67c3881, 0xc67f1d3a, 0x30e60f22, 0x9309f15
  .long 0x2c008e, 0xffe5d789, 0xffc9f22b, 0x3dff4d, 0x2c0b908c, 0xe5d0fd74, 0xc9e4a495, 0x3e0ed038, 0x30d9d6, 0x3140e4, 0x92e53, 0x336d6d, 0x30e60f22, 0x314d36eb, 0x9309f15, 0x337a4b2c
  .long 0xffdf801c, 0x368ac2, 0x198d77, 0x36b98e, 0xdf77fa40, 0x369867ad, 0x1993dbc4, 0x36c73f62, 0xffc9f22b, 0xffe5278d, 0x3dff4d, 0xffcf6ee2, 0xc9e4a495, 0xe520d56b, 0x3e0ed038, 0xcf62bb10
  .long 0xffd71250, 0xc7980, 0xffd75c2e, 0xffd62ec1, 0xd7081257, 0xc7c9f0f, 0xd75202d2, 0xd6244a66, 0x92e53, 0xffcbe3e3, 0x336d6d, 0xffc908d6, 0x9309f15, 0xcbd6d91f, 0x337a4b2c, 0xc8fb1533
  .long 0x146280, 0x240acf, 0xffee4d3d, 0x42e8c, 0x146799be, 0x2413d3ad, 0xee48cf57, 0x42f97de, 0x198d77, 0x226787, 0x36b98e, 0xffc53911, 0x1993dbc4, 0x227022c4, 0x36c73f62, 0xc52a5c0d
  .long 0x69fcd, 0x3fd383, 0xffdfef5e, 0x312d17, 0x6a17550, 0x3fe37b5f, 0xdfe75816, 0x313964f7, 0x3dff4d, 0xffe4b7d9, 0xffcf6ee2, 0xffec8147, 0x3e0ed038, 0xe4b10578, 0xcf62bb10, 0xec7c6641
  .long 0xfff5ad12, 0x13d630, 0xffc77809, 0x2fa120, 0xf5aa7cb4, 0x13db26a2, 0xc769e3ea, 0x2fad0ae3, 0xffd75c2e, 0x247c31, 0xffd62ec1, 0x2836d1, 0xd75202d2, 0x2485520b, 0xd6244a66, 0x2840e0e8
  .long 0x35c75a, 0xffcadda2, 0x2f77a2, 0xffc02ab4, 0x35d4cec8, 0xcad05680, 0x2f838282, 0xc01abb2f, 0x336d6d, 0x275b35, 0xffc908d6, 0xffd11c0f, 0x337a4b2c, 0x27650df5, 0xc8fb1533, 0xd1105373
  .long 0x8dcda, 0xfff11fbe, 0xffc3cf8d, 0xffd742f7, 0x8df11b3, 0xf11c051f, 0xc3c07d98, 0xd738c583, 0xffe175ed, 0xffc6b83c, 0x39f5af, 0x3bc6b2, 0xe16e48cf, 0xc6a9e6ec, 0x3a042f98, 0x3bd5a6f2
  .long 0x1a2f01, 0xfffc9622, 0xffe9bfd9, 0xffc34bc1, 0x1a358e2f, 0xfc954759, 0xe9ba47be, 0xc33c909e, 0x39287a, 0x3890e9, 0xfff74759, 0xfff71877, 0x3936c73f, 0x389f1053, 0xf7452a5c, 0xf7163ca1
  .long 0xffe9c2f3, 0xffe997c0, 0xffcdba27, 0xffd9acaa, 0xe9bd6285, 0xe99224b6, 0xcdad92c9, 0xd9a31311, 0xffd0ebaf, 0x118da0, 0xfff4b40d, 0xfffe9b8a, 0xd0dfe758, 0x1192045e, 0xf4b13965, 0xfe9b30cf
  .long 0xfff67434, 0x1ed9d3, 0x2ad64e, 0xffd409ab, 0xf671d087, 0x1ee18b25, 0x2ae105ec, 0xd3feab03, 0xecbaf, 0xffe2e720, 0xffdc7561, 0xffe22508, 0xecf62bb, 0xe2dfd830, 0xdc6c7c66, 0xe21d8fa0
  .long 0xfff9d008, 0xffde138f, 0xfffa126e, 0x26a880, 0xf9ce7bab, 0xde0b1208, 0xfa10f248, 0x26b22c3e, 0xfffb4898, 0x366a52, 0xfff033a1, 0xfffa0267, 0xfb4769e4, 0x3677ef8f, 0xf02fad0b, 0xfa00e746
  .long 0x15e9c9, 0xffde625c, 0xffd0ee2f, 0xffff7668, 0x15ef44a5, 0xde59f2c0, 0xd0e267f8, 0xff764592, 0x1f4e4f, 0xffff247b, 0x17a257, 0x1da135, 0x1f56244a, 0xff244413, 0x17a840e1, 0x1da89eec
  .long 0xa5dc3, 0xb7560, 0xffcd61ba, 0xfffbbd80, 0xa605b02, 0xb783df9, 0xcd550fa9, 0xfbbc6f24, 0x2f23b8, 0x76ee, 0x25b6ab, 0x1bd068, 0x2f2f8383, 0x770bc2, 0x25c01abb, 0x1bd75da0
  .long 0xffd2057c, 0xffc3a5a9, 0xffd9e337, 0x116996, 0xd1f9fadb, 0xc3968f1d, 0xd9d9adb8, 0x116df159, 0x14c3c9, 0xffe32005, 0xfff852fc, 0xffec84d9, 0x14c8fb15, 0xe318cb6d, 0xf8511053, 0xec7ff925
  .p2align 6, 0
Ldsa_wide_barrett:
  .long 0x7fe001, 0x40100381, 0x0, 0x0
  .p2align 6, 0
Ldsa_wide_threes:
  .byte 0x0, 0x1, 0x2, 0x4, 0x5, 0x6, 0x8, 0x9, 0xa, 0xc, 0xd, 0xe, 0xff, 0xff, 0xff, 0xff
  .p2align 6, 0
Ldsa_wide_bits:
  .byte 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x2, 0x4, 0x8, 0x10, 0x20, 0x40, 0x80, 0x1, 0x2, 0x4, 0x8, 0x10, 0x20, 0x40, 0x80
  .p2align 6, 0
Ldsa_wide_fields18:
  .byte 0xff, 0x0, 0x1, 0x2, 0xff, 0x2, 0x3, 0x4, 0xff, 0x4, 0x5, 0x6, 0xff, 0x6, 0x7, 0x8, 0xff, 0x7, 0x8, 0x9, 0xff, 0x9, 0xa, 0xb, 0xff, 0xb, 0xc, 0xd, 0xff, 0xd, 0xe, 0xf, 0x6, 0x0, 0x0, 0x0, 0x4, 0x0, 0x0, 0x0, 0x2, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0
  .p2align 6, 0
Ldsa_wide_fields20:
  .byte 0x0, 0x1, 0x2, 0x3, 0x2, 0x3, 0x4, 0x5, 0x5, 0x6, 0x7, 0x8, 0x7, 0x8, 0x9, 0x9, 0x6, 0x7, 0x8, 0x9, 0x8, 0x9, 0xa, 0xb, 0xb, 0xc, 0xd, 0xe, 0xd, 0xe, 0xf, 0xf, 0xc, 0x0, 0x0, 0x0, 0x8, 0x0, 0x0, 0x0, 0xc, 0x0, 0x0, 0x0, 0x8, 0x0, 0x0, 0x0
FASTP_TEXT
