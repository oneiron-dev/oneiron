#include "fastp_asm_a64.h"
/* Written by gen/main.py.
 * The Keccak pool. */

FASTP_TEXT
  .arch_extension sha3

FASTP_TEXT fastpq_keccak_rounds_apple
/* Permutes the pair in vector registers, in the frame of its caller. For the functions below, not for C. Changes x8 to x11. */
  .p2align 6
FASTP_LOCAL fastpq_keccak_rounds_apple
  FASTP_ADR x11, Lkeccak_apple_rounds10
  str x11, [sp, #8]
  eor3 v29.16b, v3.16b, v1.16b, v4.16b
  eor3 v0.16b, v11.16b, v14.16b, v25.16b
  eor3 v21.16b, v29.16b, v2.16b, v26.16b
  eor3 v20.16b, v12.16b, v9.16b, v23.16b
  eor3 v30.16b, v13.16b, v24.16b, v6.16b
  eor3 v0.16b, v0.16b, v17.16b, v19.16b
  rax1 v29.2d, v21.2d, v0.2d
  eor3 v10.16b, v30.16b, v5.16b, v31.16b
  eor3 v7.16b, v20.16b, v18.16b, v22.16b
  xar v20.2d, v15.2d, v29.2d, #61
  eor3 v30.16b, v8.16b, v27.16b, v16.16b
  rax1 v21.2d, v10.2d, v21.2d
  rax1 v0.2d, v0.2d, v7.2d
  eor3 v30.16b, v30.16b, v15.16b, v28.16b
  xar v15.2d, v5.2d, v0.2d, #2
  xar v5.2d, v22.2d, v21.2d, #36
  rax1 v10.2d, v30.2d, v10.2d
  xar v27.2d, v27.2d, v29.2d, #23
  xar v22.2d, v23.2d, v21.2d, #8
  xar v11.2d, v11.2d, v10.2d, #62
  xar v23.2d, v24.2d, v0.2d, #49
  xar v17.2d, v17.2d, v10.2d, #54
  xar v24.2d, v25.2d, v10.2d, #63
  xar v16.2d, v16.2d, v29.2d, #28
  xar v6.2d, v6.2d, v0.2d, #21
  rax1 v30.2d, v7.2d, v30.2d
  xar v7.2d, v9.2d, v21.2d, #39
  xar v12.2d, v12.2d, v21.2d, #43
  eor v25.16b, v29.16b, v28.16b
  xar v9.2d, v19.2d, v10.2d, #20
  xar v8.2d, v8.2d, v29.2d, #46
  xar v29.2d, v3.2d, v30.2d, #56
  xar v19.2d, v26.2d, v30.2d, #25
  xar v28.2d, v4.2d, v30.2d, #37
  xar v3.2d, v18.2d, v21.2d, #9
  xar v13.2d, v13.2d, v0.2d, #58
  b Lfastpq_keccak_rounds_apple_second
  .p2align 6
Lfastpq_keccak_rounds_apple_first:
  ldr x8, [sp, #8]
  bcax v1.16b, v31.16b, v3.16b, v29.16b
  xar v10.2d, v23.2d, v2.2d, #19
  bcax v24.16b, v18.16b, v7.16b, v21.16b
  xar v2.2d, v14.2d, v13.2d, #44
  bcax v12.16b, v21.16b, v22.16b, v7.16b
  xar v26.2d, v26.2d, v13.2d, #50
  xar v13.2d, v11.2d, v8.2d, #3
  bcax v11.16b, v3.16b, v16.16b, v5.16b
  bcax v8.16b, v30.16b, v19.16b, v28.16b
  bcax v23.16b, v16.16b, v29.16b, v31.16b
  bcax v29.16b, v29.16b, v5.16b, v3.16b
  bcax v14.16b, v6.16b, v21.16b, v18.16b
  bcax v31.16b, v5.16b, v31.16b, v16.16b
  bcax v3.16b, v7.16b, v6.16b, v22.16b
  bcax v16.16b, v4.16b, v27.16b, v17.16b
  bcax v7.16b, v20.16b, v28.16b, v30.16b
  bcax v21.16b, v26.16b, v4.16b, v0.16b
  bcax v22.16b, v22.16b, v18.16b, v6.16b
  bcax v6.16b, v15.16b, v9.16b, v2.16b
  bcax v18.16b, v2.16b, v10.16b, v9.16b
  bcax v5.16b, v27.16b, v0.16b, v26.16b
  bcax v27.16b, v17.16b, v26.16b, v27.16b
  bcax v2.16b, v13.16b, v2.16b, v15.16b
  bcax v26.16b, v10.16b, v15.16b, v13.16b
  bcax v13.16b, v9.16b, v13.16b, v10.16b
  bcax v28.16b, v28.16b, v25.16b, v19.16b
  eor3 v10.16b, v3.16b, v1.16b, v21.16b
  eor3 v15.16b, v11.16b, v14.16b, v16.16b
  bcax v9.16b, v0.16b, v17.16b, v4.16b
  eor3 v4.16b, v10.16b, v2.16b, v28.16b
  bcax v17.16b, v25.16b, v30.16b, v20.16b
  eor3 v30.16b, v12.16b, v8.16b, v23.16b
  eor3 v10.16b, v13.16b, v24.16b, v7.16b
  ldr q0, [x8]
  eor v9.16b, v9.16b, v0.16b
  eor3 v0.16b, v15.16b, v17.16b, v18.16b
  bcax v25.16b, v19.16b, v20.16b, v25.16b
  rax1 v19.2d, v4.2d, v0.2d
  eor3 v10.16b, v10.16b, v27.16b, v31.16b
  eor3 v30.16b, v30.16b, v26.16b, v5.16b
  xar v20.2d, v25.2d, v19.2d, #61
  eor3 v15.16b, v29.16b, v22.16b, v6.16b
  rax1 v4.2d, v10.2d, v4.2d
  rax1 v0.2d, v0.2d, v30.2d
  eor3 v25.16b, v15.16b, v25.16b, v9.16b
  xar v15.2d, v27.2d, v0.2d, #2
  xar v5.2d, v5.2d, v4.2d, #36
  rax1 v10.2d, v25.2d, v10.2d
  xar v27.2d, v22.2d, v19.2d, #23
  xar v22.2d, v23.2d, v4.2d, #8
  xar v11.2d, v11.2d, v10.2d, #62
  xar v23.2d, v24.2d, v0.2d, #49
  xar v17.2d, v17.2d, v10.2d, #54
  xar v24.2d, v16.2d, v10.2d, #63
  xar v16.2d, v6.2d, v19.2d, #28
  xar v6.2d, v7.2d, v0.2d, #21
  rax1 v30.2d, v30.2d, v25.2d
  xar v7.2d, v8.2d, v4.2d, #39
  xar v12.2d, v12.2d, v4.2d, #43
  eor v25.16b, v19.16b, v9.16b
  xar v9.2d, v18.2d, v10.2d, #20
  xar v8.2d, v29.2d, v19.2d, #46
  xar v29.2d, v3.2d, v30.2d, #56
  xar v19.2d, v28.2d, v30.2d, #25
  xar v28.2d, v21.2d, v30.2d, #37
  xar v3.2d, v26.2d, v4.2d, #9
  xar v13.2d, v13.2d, v0.2d, #58
Lfastpq_keccak_rounds_apple_second:
  ldr x9, [sp, #8]
  bcax v26.16b, v11.16b, v3.16b, v15.16b
  xar v10.2d, v14.2d, v10.2d, #19
  bcax v18.16b, v17.16b, v22.16b, v23.16b
  xar v14.2d, v2.2d, v30.2d, #44
  bcax v4.16b, v23.16b, v28.16b, v22.16b
  xar v2.2d, v1.2d, v30.2d, #50
  xar v1.2d, v31.2d, v0.2d, #3
  bcax v31.16b, v3.16b, v27.16b, v19.16b
  bcax v0.16b, v29.16b, v24.16b, v8.16b
  bcax v21.16b, v27.16b, v15.16b, v11.16b
  bcax v30.16b, v15.16b, v19.16b, v3.16b
  bcax v23.16b, v16.16b, v23.16b, v17.16b
  bcax v11.16b, v19.16b, v11.16b, v27.16b
  bcax v22.16b, v22.16b, v16.16b, v28.16b
  bcax v19.16b, v9.16b, v12.16b, v6.16b
  bcax v27.16b, v7.16b, v8.16b, v29.16b
  bcax v3.16b, v2.16b, v9.16b, v25.16b
  bcax v16.16b, v28.16b, v17.16b, v16.16b
  bcax v17.16b, v5.16b, v20.16b, v14.16b
  bcax v28.16b, v14.16b, v10.16b, v20.16b
  bcax v15.16b, v12.16b, v25.16b, v2.16b
  bcax v2.16b, v6.16b, v2.16b, v12.16b
  bcax v14.16b, v1.16b, v14.16b, v5.16b
  bcax v12.16b, v10.16b, v5.16b, v1.16b
  bcax v1.16b, v20.16b, v1.16b, v10.16b
  bcax v10.16b, v8.16b, v13.16b, v24.16b
  eor3 v20.16b, v22.16b, v26.16b, v3.16b
  eor3 v8.16b, v31.16b, v23.16b, v19.16b
  bcax v5.16b, v25.16b, v6.16b, v9.16b
  eor3 v25.16b, v20.16b, v14.16b, v10.16b
  bcax v6.16b, v13.16b, v29.16b, v7.16b
  eor3 v9.16b, v4.16b, v0.16b, v21.16b
  eor3 v29.16b, v1.16b, v18.16b, v27.16b
  ldr q20, [x9, #32]
  eor v5.16b, v5.16b, v20.16b
  eor3 v8.16b, v8.16b, v6.16b, v28.16b
  bcax v13.16b, v24.16b, v7.16b, v13.16b
  rax1 v24.2d, v25.2d, v8.2d
  eor3 v7.16b, v29.16b, v2.16b, v11.16b
  eor3 v20.16b, v9.16b, v12.16b, v15.16b
  ldr x10, [x9, #56]
  add x8, x9, #64
  str x8, [sp, #8]
  xar v9.2d, v13.2d, v24.2d, #61
  eor3 v29.16b, v30.16b, v16.16b, v17.16b
  rax1 v25.2d, v7.2d, v25.2d
  rax1 v8.2d, v8.2d, v20.2d
  eor3 v13.16b, v29.16b, v13.16b, v5.16b
  xar v29.2d, v2.2d, v8.2d, #2
  xar v15.2d, v15.2d, v25.2d, #36
  rax1 v2.2d, v13.2d, v7.2d
  xar v16.2d, v16.2d, v24.2d, #23
  xar v7.2d, v21.2d, v25.2d, #8
  xar v31.2d, v31.2d, v2.2d, #62
  xar v21.2d, v18.2d, v8.2d, #49
  xar v18.2d, v6.2d, v2.2d, #54
  xar v19.2d, v19.2d, v2.2d, #63
  xar v6.2d, v17.2d, v24.2d, #28
  xar v17.2d, v27.2d, v8.2d, #21
  rax1 v13.2d, v20.2d, v13.2d
  xar v20.2d, v0.2d, v25.2d, #39
  xar v27.2d, v4.2d, v25.2d, #43
  eor v0.16b, v24.16b, v5.16b
  xar v4.2d, v28.2d, v2.2d, #20
  xar v28.2d, v30.2d, v24.2d, #46
  xar v30.2d, v22.2d, v13.2d, #56
  xar v5.2d, v10.2d, v13.2d, #25
  xar v22.2d, v3.2d, v13.2d, #37
  xar v3.2d, v12.2d, v25.2d, #9
  xar v25.2d, v1.2d, v8.2d, #58
  cbnz x10, Lfastpq_keccak_rounds_apple_first
  ldr x8, [sp, #8]
  bcax v1.16b, v31.16b, v3.16b, v29.16b
  xar v10.2d, v23.2d, v2.2d, #19
  bcax v24.16b, v18.16b, v7.16b, v21.16b
  xar v2.2d, v14.2d, v13.2d, #44
  bcax v12.16b, v21.16b, v22.16b, v7.16b
  xar v14.2d, v26.2d, v13.2d, #50
  xar v13.2d, v11.2d, v8.2d, #3
  bcax v11.16b, v3.16b, v16.16b, v5.16b
  bcax v26.16b, v30.16b, v19.16b, v28.16b
  bcax v23.16b, v16.16b, v29.16b, v31.16b
  bcax v8.16b, v29.16b, v5.16b, v3.16b
  bcax v21.16b, v6.16b, v21.16b, v18.16b
  bcax v31.16b, v5.16b, v31.16b, v16.16b
  bcax v3.16b, v7.16b, v6.16b, v22.16b
  bcax v5.16b, v4.16b, v27.16b, v17.16b
  bcax v29.16b, v20.16b, v28.16b, v30.16b
  bcax v16.16b, v14.16b, v4.16b, v0.16b
  bcax v7.16b, v22.16b, v18.16b, v6.16b
  bcax v18.16b, v15.16b, v9.16b, v2.16b
  bcax v6.16b, v2.16b, v10.16b, v9.16b
  bcax v22.16b, v27.16b, v0.16b, v14.16b
  bcax v14.16b, v17.16b, v14.16b, v27.16b
  bcax v27.16b, v13.16b, v2.16b, v15.16b
  bcax v15.16b, v10.16b, v15.16b, v13.16b
  bcax v13.16b, v9.16b, v13.16b, v10.16b
  bcax v10.16b, v28.16b, v25.16b, v19.16b
  bcax v28.16b, v0.16b, v17.16b, v4.16b
  bcax v9.16b, v25.16b, v30.16b, v20.16b
  ldr q17, [x8]
  eor v4.16b, v28.16b, v17.16b
  bcax v17.16b, v19.16b, v20.16b, v25.16b
  ret
FASTP_END fastpq_keccak_rounds_apple

FASTP_TEXT fastpq_keccak_one136_apple
/* Adds x2 blocks of 136 bytes at x1 to the 25 words at x0, permuting after each. */
  .p2align 6
FASTP_LOCAL fastpq_keccak_one136_apple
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
  sub sp, sp, #96
  .cfi_def_cfa 31, 176
  ldp d4, d5, [x0]
  ldp d14, d22, [x0, #16]
  ldp d16, d18, [x0, #32]
  ldp d6, d13, [x0, #48]
  ldp d15, d27, [x0, #64]
  ldp d17, d9, [x0, #80]
  ldp d29, d26, [x0, #96]
  ldp d10, d7, [x0, #112]
  ldp d21, d24, [x0, #128]
  ldp d12, d3, [x0, #144]
  ldp d8, d11, [x0, #160]
  ldp d31, d23, [x0, #176]
  ldr d1, [x0, #192]
Lfastpq_keccak_one136_apple_block:
  ldp d20, d30, [x1]
  eor v28.16b, v4.16b, v20.16b
  eor v25.16b, v5.16b, v30.16b
  ldp d20, d30, [x1, #16]
  eor v5.16b, v14.16b, v20.16b
  eor v22.16b, v22.16b, v30.16b
  ldp d20, d30, [x1, #32]
  eor v4.16b, v16.16b, v20.16b
  eor v16.16b, v18.16b, v30.16b
  ldp d20, d30, [x1, #48]
  eor v19.16b, v6.16b, v20.16b
  eor v13.16b, v13.16b, v30.16b
  ldp d20, d30, [x1, #64]
  eor v18.16b, v15.16b, v20.16b
  eor v2.16b, v27.16b, v30.16b
  ldp d20, d30, [x1, #80]
  eor v15.16b, v17.16b, v20.16b
  eor v17.16b, v9.16b, v30.16b
  ldp d20, d30, [x1, #96]
  eor v6.16b, v29.16b, v20.16b
  eor v9.16b, v26.16b, v30.16b
  ldp d20, d30, [x1, #112]
  eor v26.16b, v10.16b, v20.16b
  ldr d20, [x1, #128]
  eor v27.16b, v7.16b, v30.16b
  add x1, x1, #136
  eor v14.16b, v21.16b, v20.16b
  bl fastpq_keccak_rounds_apple
  sub x2, x2, #1
  cbnz x2, Lfastpq_keccak_one136_apple_block
  stp d4, d5, [x0]
  stp d14, d22, [x0, #16]
  stp d16, d18, [x0, #32]
  stp d6, d13, [x0, #48]
  stp d15, d27, [x0, #64]
  stp d17, d9, [x0, #80]
  stp d29, d26, [x0, #96]
  stp d10, d7, [x0, #112]
  stp d21, d24, [x0, #128]
  stp d12, d3, [x0, #144]
  stp d8, d11, [x0, #160]
  stp d31, d23, [x0, #176]
  str d1, [x0, #192]
  add sp, sp, #96
  .cfi_def_cfa 31, 80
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
FASTP_END fastpq_keccak_one136_apple

FASTP_TEXT fastpq_keccak_one168_apple
/* Adds x2 blocks of 168 bytes at x1 to the 25 words at x0, permuting after each. */
  .p2align 6
FASTP_LOCAL fastpq_keccak_one168_apple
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
  sub sp, sp, #96
  .cfi_def_cfa 31, 176
  ldp d4, d5, [x0]
  ldp d14, d22, [x0, #16]
  ldp d16, d18, [x0, #32]
  ldp d6, d13, [x0, #48]
  ldp d15, d27, [x0, #64]
  ldp d17, d9, [x0, #80]
  ldp d29, d26, [x0, #96]
  ldp d10, d7, [x0, #112]
  ldp d21, d24, [x0, #128]
  ldp d12, d3, [x0, #144]
  ldp d8, d11, [x0, #160]
  ldp d31, d23, [x0, #176]
  ldr d1, [x0, #192]
Lfastpq_keccak_one168_apple_block:
  ldp d20, d30, [x1]
  eor v28.16b, v4.16b, v20.16b
  eor v25.16b, v5.16b, v30.16b
  ldp d20, d30, [x1, #16]
  eor v5.16b, v14.16b, v20.16b
  eor v22.16b, v22.16b, v30.16b
  ldp d20, d30, [x1, #32]
  eor v4.16b, v16.16b, v20.16b
  eor v16.16b, v18.16b, v30.16b
  ldp d20, d30, [x1, #48]
  eor v19.16b, v6.16b, v20.16b
  eor v13.16b, v13.16b, v30.16b
  ldp d20, d30, [x1, #64]
  eor v18.16b, v15.16b, v20.16b
  eor v2.16b, v27.16b, v30.16b
  ldp d20, d30, [x1, #80]
  eor v15.16b, v17.16b, v20.16b
  eor v17.16b, v9.16b, v30.16b
  ldp d20, d30, [x1, #96]
  eor v6.16b, v29.16b, v20.16b
  eor v9.16b, v26.16b, v30.16b
  ldp d20, d30, [x1, #112]
  eor v26.16b, v10.16b, v20.16b
  eor v27.16b, v7.16b, v30.16b
  ldp d20, d30, [x1, #128]
  eor v14.16b, v21.16b, v20.16b
  eor v24.16b, v24.16b, v30.16b
  ldp d20, d30, [x1, #144]
  eor v12.16b, v12.16b, v20.16b
  ldr d20, [x1, #160]
  eor v3.16b, v3.16b, v30.16b
  add x1, x1, #168
  eor v8.16b, v8.16b, v20.16b
  bl fastpq_keccak_rounds_apple
  sub x2, x2, #1
  cbnz x2, Lfastpq_keccak_one168_apple_block
  stp d4, d5, [x0]
  stp d14, d22, [x0, #16]
  stp d16, d18, [x0, #32]
  stp d6, d13, [x0, #48]
  stp d15, d27, [x0, #64]
  stp d17, d9, [x0, #80]
  stp d29, d26, [x0, #96]
  stp d10, d7, [x0, #112]
  stp d21, d24, [x0, #128]
  stp d12, d3, [x0, #144]
  stp d8, d11, [x0, #160]
  stp d31, d23, [x0, #176]
  str d1, [x0, #192]
  add sp, sp, #96
  .cfi_def_cfa 31, 80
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
FASTP_END fastpq_keccak_one168_apple

FASTP_TEXT fastpq_keccak_chain1_apple
/* chain1 of c/machine.h, on the pair from x0 + 208 on. Slot 1 is permuted too. */
  .p2align 6
FASTP_LOCAL fastpq_keccak_chain1_apple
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
  sub sp, sp, #96
  .cfi_def_cfa 31, 176
  ldp q4, q5, [x0, #208]
  ldp q14, q22, [x0, #240]
  ldp q16, q18, [x0, #272]
  ldp q6, q13, [x0, #304]
  ldp q15, q27, [x0, #336]
  ldp q17, q9, [x0, #368]
  ldp q29, q26, [x0, #400]
  ldp q10, q7, [x0, #432]
  ldp q21, q24, [x0, #464]
  ldp q12, q3, [x0, #496]
  ldp q8, q11, [x0, #528]
  ldp q31, q23, [x0, #560]
  ldr q1, [x0, #592]
Lfastpq_keccak_chain1_apple_block:
  ldp d20, d30, [x2]
  eor v28.16b, v4.16b, v20.16b
  eor v25.16b, v5.16b, v30.16b
  ldp d20, d30, [x2, #16]
  eor v5.16b, v14.16b, v20.16b
  eor v22.16b, v22.16b, v30.16b
  ldp d20, d30, [x2, #32]
  eor v4.16b, v16.16b, v20.16b
  eor v16.16b, v18.16b, v30.16b
  ldp d20, d30, [x2, #48]
  eor v19.16b, v6.16b, v20.16b
  eor v13.16b, v13.16b, v30.16b
  ldp d20, d30, [x2, #64]
  eor v18.16b, v15.16b, v20.16b
  eor v2.16b, v27.16b, v30.16b
  ldp d20, d30, [x2, #80]
  eor v15.16b, v17.16b, v20.16b
  eor v17.16b, v9.16b, v30.16b
  ldp d20, d30, [x2, #96]
  eor v6.16b, v29.16b, v20.16b
  eor v9.16b, v26.16b, v30.16b
  ldp d20, d30, [x2, #112]
  eor v26.16b, v10.16b, v20.16b
  ldr d20, [x2, #128]
  eor v27.16b, v7.16b, v30.16b
  add x2, x2, #136
  eor v14.16b, v21.16b, v20.16b
  bl fastpq_keccak_rounds_apple
  sub x3, x3, #1
  cbnz x3, Lfastpq_keccak_chain1_apple_block
  stp d4, d5, [x1]
  stp d14, d22, [x1, #16]
  stp d16, d18, [x1, #32]
  stp d6, d13, [x1, #48]
  stp q4, q5, [x0, #208]
  stp q14, q22, [x0, #240]
  stp q16, q18, [x0, #272]
  stp q6, q13, [x0, #304]
  stp q15, q27, [x0, #336]
  stp q17, q9, [x0, #368]
  stp q29, q26, [x0, #400]
  stp q10, q7, [x0, #432]
  stp q21, q24, [x0, #464]
  stp q12, q3, [x0, #496]
  stp q8, q11, [x0, #528]
  stp q31, q23, [x0, #560]
  str q1, [x0, #592]
  add sp, sp, #96
  .cfi_def_cfa 31, 80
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
FASTP_END fastpq_keccak_chain1_apple

FASTP_TEXT fastpq_keccak_run2_apple
/* run2 of c/machine.h, on the pair from x0 + 208 on. */
  .p2align 6
FASTP_LOCAL fastpq_keccak_run2_apple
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
  sub sp, sp, #96
  .cfi_def_cfa 31, 176
  ldp q4, q5, [x0, #208]
  ldp q14, q22, [x0, #240]
  ldp q16, q18, [x0, #272]
  ldp q6, q13, [x0, #304]
  ldp q15, q27, [x0, #336]
  ldp q17, q9, [x0, #368]
  ldp q29, q26, [x0, #400]
  ldp q10, q7, [x0, #432]
  ldp q21, q24, [x0, #464]
  ldp q12, q3, [x0, #496]
  ldp q8, q11, [x0, #528]
  ldp q31, q23, [x0, #560]
  ldr q1, [x0, #592]
Lfastpq_keccak_run2_apple_block:
  ldr q20, [x2]
  ldr q30, [x3]
  zip1 v0.2d, v20.2d, v30.2d
  zip2 v30.2d, v20.2d, v30.2d
  ldr q20, [x2, #16]
  eor v25.16b, v5.16b, v30.16b
  ldr q30, [x3, #16]
  eor v28.16b, v4.16b, v0.16b
  zip1 v0.2d, v20.2d, v30.2d
  zip2 v30.2d, v20.2d, v30.2d
  ldr q20, [x2, #32]
  eor v22.16b, v22.16b, v30.16b
  ldr q30, [x3, #32]
  eor v5.16b, v14.16b, v0.16b
  zip1 v0.2d, v20.2d, v30.2d
  zip2 v30.2d, v20.2d, v30.2d
  ldr q20, [x2, #48]
  eor v4.16b, v16.16b, v0.16b
  eor v16.16b, v18.16b, v30.16b
  ldr q30, [x3, #48]
  zip1 v0.2d, v20.2d, v30.2d
  zip2 v30.2d, v20.2d, v30.2d
  ldr q20, [x2, #64]
  eor v13.16b, v13.16b, v30.16b
  ldr q30, [x3, #64]
  eor v19.16b, v6.16b, v0.16b
  zip1 v0.2d, v20.2d, v30.2d
  zip2 v30.2d, v20.2d, v30.2d
  ldr q20, [x2, #80]
  eor v2.16b, v27.16b, v30.16b
  ldr q30, [x3, #80]
  eor v18.16b, v15.16b, v0.16b
  zip1 v0.2d, v20.2d, v30.2d
  zip2 v30.2d, v20.2d, v30.2d
  ldr q20, [x2, #96]
  eor v15.16b, v17.16b, v0.16b
  eor v17.16b, v9.16b, v30.16b
  ldr q30, [x3, #96]
  zip1 v0.2d, v20.2d, v30.2d
  zip2 v30.2d, v20.2d, v30.2d
  ldr q20, [x2, #112]
  eor v9.16b, v26.16b, v30.16b
  ldr q30, [x3, #112]
  eor v6.16b, v29.16b, v0.16b
  zip1 v0.2d, v20.2d, v30.2d
  zip2 v30.2d, v20.2d, v30.2d
  ldr d20, [x2, #128]
  add x2, x2, #136
  eor v27.16b, v7.16b, v30.16b
  ldr d30, [x3, #128]
  eor v26.16b, v10.16b, v0.16b
  add x3, x3, #136
  zip1 v20.2d, v20.2d, v30.2d
  eor v14.16b, v21.16b, v20.16b
  bl fastpq_keccak_rounds_apple
  zip2 v20.2d, v4.2d, v5.2d
  zip2 v30.2d, v14.2d, v22.2d
  add x11, x1, #896
  sub x4, x4, #1
  zip2 v0.2d, v16.2d, v18.2d
  zip2 v2.2d, v6.2d, v13.2d
  stp d4, d5, [x1]
  stp d14, d22, [x1, #16]
  zip2 v19.2d, v15.2d, v27.2d
  zip2 v25.2d, v17.2d, v9.2d
  stp q20, q30, [x11]
  stp d16, d18, [x1, #32]
  stp q0, q2, [x11, #32]
  zip2 v20.2d, v29.2d, v26.2d
  zip2 v30.2d, v10.2d, v7.2d
  stp d6, d13, [x1, #48]
  stp q19, q25, [x11, #64]
  zip2 v0.2d, v21.2d, v24.2d
  zip2 v2.2d, v12.2d, v3.2d
  stp d15, d27, [x1, #64]
  zip2 v19.2d, v8.2d, v11.2d
  stp d17, d9, [x1, #80]
  stp d29, d26, [x1, #96]
  stp d10, d7, [x1, #112]
  stp d21, d24, [x1, #128]
  stp d12, d3, [x1, #144]
  str d8, [x1, #160]
  add x1, x1, x5
  stp q20, q30, [x11, #96]
  stp q0, q2, [x11, #128]
  str d19, [x11, #160]
  cbnz x4, Lfastpq_keccak_run2_apple_block
  stp q4, q5, [x0, #208]
  stp q14, q22, [x0, #240]
  stp q16, q18, [x0, #272]
  stp q6, q13, [x0, #304]
  stp q15, q27, [x0, #336]
  stp q17, q9, [x0, #368]
  stp q29, q26, [x0, #400]
  stp q10, q7, [x0, #432]
  stp q21, q24, [x0, #464]
  stp q12, q3, [x0, #496]
  stp q8, q11, [x0, #528]
  stp q31, q23, [x0, #560]
  str q1, [x0, #592]
  add sp, sp, #96
  .cfi_def_cfa 31, 80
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
FASTP_END fastpq_keccak_run2_apple

FASTP_TEXT fastpq_keccak_run3_apple
/* run3 of c/machine.h. Slot 2 is the first 25 words at x0, the other two are interleaved word by word in 50 words from x0 + 208 on. */
  .p2align 6
FASTP_LOCAL fastpq_keccak_run3_apple
  sub sp, sp, #160
  .cfi_def_cfa 31, 160
  stp x19, x20, [sp, #0]
  stp x21, x22, [sp, #16]
  stp x23, x24, [sp, #32]
  stp x25, x26, [sp, #48]
  stp x27, x28, [sp, #64]
  stp x29, x30, [sp, #80]
  stp d8, d9, [sp, #96]
  stp d10, d11, [sp, #112]
  stp d12, d13, [sp, #128]
  stp d14, d15, [sp, #144]
  .cfi_offset 19, -160
  .cfi_offset 20, -152
  .cfi_offset 21, -144
  .cfi_offset 22, -136
  .cfi_offset 23, -128
  .cfi_offset 24, -120
  .cfi_offset 25, -112
  .cfi_offset 26, -104
  .cfi_offset 27, -96
  .cfi_offset 28, -88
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
  sub sp, sp, #96
  .cfi_def_cfa 31, 256
  stp x0, x1, [sp, #16]
  stp x2, x3, [sp, #32]
  stp x4, x5, [sp, #48]
  ldp q31, q30, [x0, #208]
  ldp q29, q28, [x0, #240]
  ldp q27, q26, [x0, #272]
  ldp q25, q24, [x0, #304]
  ldp q23, q22, [x0, #336]
  ldp q21, q20, [x0, #368]
  ldp q19, q18, [x0, #400]
  ldp q17, q16, [x0, #432]
  ldp q15, q14, [x0, #464]
  ldp q13, q12, [x0, #496]
  ldp q11, q10, [x0, #528]
  ldp q9, q8, [x0, #560]
  ldr q7, [x0, #592]
  ldp x30, x29, [x0]
  ldp x28, x27, [x0, #16]
  ldp x26, x25, [x0, #32]
  ldp x24, x23, [x0, #48]
  ldp x22, x21, [x0, #64]
  ldp x20, x19, [x0, #80]
  ldp x17, x16, [x0, #96]
  ldp x15, x14, [x0, #112]
  ldp x13, x12, [x0, #128]
  ldp x11, x10, [x0, #144]
  ldp x9, x8, [x0, #160]
  ldp x7, x6, [x0, #176]
  ldr x5, [x0, #192]
Lfastpq_keccak_run3_apple_block:
  ldp x2, x3, [sp, #32]
  FASTP_ADR x4, Lkeccak_apple_rounds11
  str x4, [sp, #8]
  ldr q0, [x2]
  ldr q1, [x3]
  add x0, x2, #136
  add x1, x3, #136
  stp x0, x1, [sp, #32]
  zip1 v2.2d, v0.2d, v1.2d
  zip2 v1.2d, v0.2d, v1.2d
  ldr q0, [x2, #16]
  eor v30.16b, v30.16b, v1.16b
  ldr q1, [x3, #16]
  eor v31.16b, v31.16b, v2.16b
  zip1 v2.2d, v0.2d, v1.2d
  zip2 v1.2d, v0.2d, v1.2d
  ldr q0, [x2, #32]
  eor v28.16b, v28.16b, v1.16b
  ldr q1, [x3, #32]
  eor v29.16b, v29.16b, v2.16b
  zip1 v2.2d, v0.2d, v1.2d
  zip2 v1.2d, v0.2d, v1.2d
  ldr q0, [x2, #48]
  eor v26.16b, v26.16b, v1.16b
  ldr q1, [x3, #48]
  eor v27.16b, v27.16b, v2.16b
  zip1 v2.2d, v0.2d, v1.2d
  zip2 v1.2d, v0.2d, v1.2d
  ldr q0, [x2, #64]
  eor v24.16b, v24.16b, v1.16b
  ldr q1, [x3, #64]
  eor v25.16b, v25.16b, v2.16b
  zip1 v2.2d, v0.2d, v1.2d
  zip2 v1.2d, v0.2d, v1.2d
  ldr q0, [x2, #80]
  eor v22.16b, v22.16b, v1.16b
  ldr q1, [x3, #80]
  eor v23.16b, v23.16b, v2.16b
  zip1 v2.2d, v0.2d, v1.2d
  zip2 v1.2d, v0.2d, v1.2d
  ldr q0, [x2, #96]
  eor v20.16b, v20.16b, v1.16b
  ldr q1, [x3, #96]
  eor v21.16b, v21.16b, v2.16b
  zip1 v2.2d, v0.2d, v1.2d
  zip2 v1.2d, v0.2d, v1.2d
  ldr q0, [x2, #112]
  eor v18.16b, v18.16b, v1.16b
  ldr q1, [x3, #112]
  eor v19.16b, v19.16b, v2.16b
  zip1 v2.2d, v0.2d, v1.2d
  zip2 v1.2d, v0.2d, v1.2d
  ldr d0, [x2, #128]
  eor v16.16b, v16.16b, v1.16b
  ldr d1, [x3, #128]
  eor v17.16b, v17.16b, v2.16b
  zip1 v0.2d, v0.2d, v1.2d
  eor v15.16b, v15.16b, v0.16b
  .p2align 6
Lfastpq_keccak_run3_apple_first:
  str x25, [sp]
  eor x2, x25, x30
  eor x1, x29, x24
  eor x3, x28, x23
  eor x4, x27, x22
  eor x0, x26, x21
  eor x2, x2, x20
  eor x25, x1, x19
  eor x1, x3, x17
  eor x3, x4, x16
  eor x4, x0, x15
  eor x2, x2, x14
  eor x0, x25, x13
  eor3 v1.16b, v31.16b, v26.16b, v21.16b
  eor x25, x1, x12
  eor x1, x3, x11
  eor3 v2.16b, v30.16b, v25.16b, v20.16b
  eor x3, x4, x10
  eor x2, x2, x9
  eor3 v3.16b, v29.16b, v24.16b, v19.16b
  eor x4, x0, x8
  eor3 v6.16b, v28.16b, v23.16b, v18.16b
  eor x25, x25, x7
  eor x1, x1, x6
  eor3 v5.16b, v27.16b, v22.16b, v17.16b
  eor x0, x3, x5
  ror x3, x25, #63
  eor x3, x2, x3
  ror x2, x2, #63
  eor x2, x1, x2
  ror x1, x1, #63
  eor x1, x4, x1
  ror x4, x4, #63
  eor x4, x0, x4
  ror x0, x0, #63
  eor3 v0.16b, v1.16b, v16.16b, v11.16b
  eor x0, x25, x0
  eor x30, x4, x30
  eor3 v4.16b, v2.16b, v15.16b, v10.16b
  eor x25, x3, x29
  eor x29, x1, x28
  eor3 v3.16b, v3.16b, v14.16b, v9.16b
  eor x28, x0, x27
  eor x27, x2, x26
  eor3 v6.16b, v6.16b, v13.16b, v8.16b
  eor x26, x3, x24
  eor3 v2.16b, v5.16b, v12.16b, v7.16b
  eor x23, x1, x23
  eor x24, x0, x22
  rax1 v5.2d, v0.2d, v3.2d
  eor x22, x2, x21
  eor x21, x4, x20
  rax1 v3.2d, v3.2d, v2.2d
  eor x20, x3, x19
  eor x19, x1, x17
  rax1 v1.2d, v2.2d, v4.2d
  eor x17, x0, x16
  rax1 v2.2d, v4.2d, v6.2d
  eor x16, x2, x15
  eor x14, x4, x14
  rax1 v4.2d, v6.2d, v0.2d
  eor x15, x3, x13
  eor x13, x1, x12
  eor v6.16b, v1.16b, v31.16b
  eor x12, x0, x11
  xar v0.2d, v25.2d, v5.2d, #20
  eor x10, x2, x10
  eor x9, x4, x9
  xar v31.2d, v19.2d, v2.2d, #21
  eor x11, x3, x8
  eor x1, x1, x7
  xar v25.2d, v13.2d, v3.2d, #43
  eor x7, x0, x6
  eor x0, x2, x5
  xar v13.2d, v7.2d, v4.2d, #50
  ldr x3, [sp]
  bcax v7.16b, v6.16b, v31.16b, v0.16b
  eor x8, x4, x3
  ror x25, x25, #63
  bcax v19.16b, v0.16b, v25.16b, v31.16b
  ror x3, x29, #2
  ror x5, x28, #36
  bcax v31.16b, v31.16b, v13.16b, v25.16b
  ror x4, x27, #37
  ror x2, x8, #28
  bcax v25.16b, v25.16b, v6.16b, v13.16b
  ror x6, x26, #20
  bcax v13.16b, v13.16b, v0.16b, v6.16b
  ror x29, x23, #58
  ror x28, x24, #9
  xar v6.2d, v28.2d, v3.2d, #36
  ror x26, x22, #44
  ror x8, x21, #61
  xar v22.2d, v22.2d, v4.2d, #44
  ror x23, x20, #54
  xar v21.2d, v21.2d, v1.2d, #61
  ror x21, x19, #21
  ror x22, x17, #39
  xar v0.2d, v15.2d, v5.2d, #19
  ror x19, x16, #25
  ror x24, x14, #23
  xar v15.2d, v9.2d, v2.2d, #3
  ror x20, x15, #19
  ror x13, x13, #49
  bcax v9.16b, v6.16b, v21.16b, v22.16b
  ror x16, x12, #43
  bcax v28.16b, v22.16b, v0.16b, v21.16b
  ror x17, x10, #56
  ror x15, x9, #46
  bcax v21.16b, v21.16b, v15.16b, v0.16b
  ror x14, x11, #62
  ror x27, x1, #3
  bcax v0.16b, v0.16b, v6.16b, v15.16b
  ror x12, x7, #8
  ror x11, x0, #50
  bcax v22.16b, v15.16b, v22.16b, v6.16b
  bic x9, x21, x6
  xar v6.2d, v30.2d, v5.2d, #63
  bic x7, x16, x21
  bic x0, x11, x16
  xar v15.2d, v24.2d, v2.2d, #58
  eor x10, x21, x0
  bic x0, x30, x11
  xar v30.2d, v18.2d, v3.2d, #39
  eor x21, x16, x0
  xar v18.2d, v12.2d, v4.2d, #56
  bic x0, x6, x30
  eor x11, x11, x0
  xar v11.2d, v11.2d, v1.2d, #46
  eor x30, x30, x9
  eor x16, x6, x7
  bcax v24.16b, v6.16b, v30.16b, v15.16b
  bic x9, x8, x26
  bic x1, x20, x8
  bcax v12.16b, v15.16b, v18.16b, v30.16b
  bic x7, x27, x20
  bcax v30.16b, v30.16b, v11.16b, v18.16b
  eor x7, x8, x7
  bic x6, x5, x27
  bcax v18.16b, v18.16b, v6.16b, v11.16b
  eor x0, x20, x6
  bic x6, x26, x5
  bcax v11.16b, v11.16b, v15.16b, v6.16b
  eor x20, x27, x6
  eor x9, x5, x9
  xar v6.2d, v27.2d, v4.2d, #37
  eor x27, x26, x1
  xar v26.2d, v26.2d, v1.2d, #28
  bic x8, x22, x29
  bic x26, x17, x22
  xar v15.2d, v20.2d, v5.2d, #54
  bic x1, x15, x17
  eor x5, x22, x1
  xar v27.2d, v14.2d, v2.2d, #49
  bic x6, x25, x15
  xar v20.2d, v8.2d, v3.2d, #8
  eor x6, x17, x6
  bic x1, x29, x25
  bcax v8.16b, v6.16b, v15.16b, v26.16b
  eor x15, x15, x1
  eor x17, x25, x8
  bcax v14.16b, v26.16b, v27.16b, v15.16b
  eor x8, x29, x26
  bic x1, x23, x2
  bcax v15.16b, v15.16b, v20.16b, v27.16b
  bic x25, x13, x23
  bcax v27.16b, v27.16b, v6.16b, v20.16b
  bic x22, x12, x13
  eor x29, x23, x22
  bcax v20.16b, v20.16b, v26.16b, v6.16b
  bic x26, x4, x12
  eor x23, x13, x26
  xar v2.2d, v29.2d, v2.2d, #2
  bic x22, x2, x4
  eor x13, x12, x22
  xar v23.2d, v23.2d, v3.2d, #9
  eor x26, x4, x1
  xar v3.2d, v17.2d, v4.2d, #25
  eor x12, x2, x25
  ldr x22, [sp, #8]
  ldr q29, [x22]
  xar v4.2d, v16.2d, v1.2d, #23
  ldr x2, [x22, #16]
  xar v6.2d, v10.2d, v5.2d, #62
  bic x25, x19, x28
  bcax v17.16b, v2.16b, v3.16b, v23.16b
  bic x4, x24, x19
  bic x22, x14, x24
  bcax v1.16b, v23.16b, v4.16b, v3.16b
  eor x1, x19, x22
  bic x19, x3, x14
  bcax v26.16b, v3.16b, v6.16b, v4.16b
  eor x22, x24, x19
  bic x19, x28, x3
  bcax v16.16b, v4.16b, v2.16b, v6.16b
  eor x19, x14, x19
  bcax v2.16b, v6.16b, v23.16b, v2.16b
  eor x24, x3, x25
  eor x28, x28, x4
  eor v29.16b, v7.16b, v29.16b
  eor x4, x30, x2
Lfastpq_keccak_run3_apple_second:
  str x9, [sp]
  eor x25, x9, x4
  eor x3, x16, x27
  eor x30, x10, x7
  eor x9, x21, x0
  eor x14, x11, x20
  eor x2, x25, x17
  eor x25, x3, x8
  eor x3, x30, x5
  eor x30, x9, x6
  eor x9, x14, x15
  eor x14, x2, x26
  eor x2, x25, x12
  eor3 v5.16b, v29.16b, v9.16b, v24.16b
  eor x25, x3, x29
  eor x30, x30, x23
  eor3 v4.16b, v19.16b, v28.16b, v12.16b
  eor x3, x9, x13
  eor x14, x14, x24
  eor3 v3.16b, v31.16b, v21.16b, v30.16b
  eor x2, x2, x28
  eor3 v10.16b, v25.16b, v0.16b, v18.16b
  eor x25, x25, x1
  eor x9, x30, x22
  eor3 v7.16b, v13.16b, v22.16b, v11.16b
  eor x3, x3, x19
  ror x30, x25, #63
  eor x30, x14, x30
  ror x14, x14, #63
  eor x14, x9, x14
  ror x9, x9, #63
  eor x9, x2, x9
  ror x2, x2, #63
  eor x2, x3, x2
  ror x3, x3, #63
  eor3 v23.16b, v5.16b, v8.16b, v17.16b
  eor x3, x25, x3
  eor x4, x2, x4
  eor3 v6.16b, v4.16b, v14.16b, v1.16b
  eor x16, x30, x16
  eor x25, x9, x10
  eor3 v4.16b, v3.16b, v15.16b, v26.16b
  eor x21, x3, x21
  eor x10, x14, x11
  eor3 v5.16b, v10.16b, v27.16b, v16.16b
  eor x27, x30, x27
  eor3 v3.16b, v7.16b, v20.16b, v2.16b
  eor x11, x9, x7
  eor x0, x3, x0
  rax1 v10.2d, v23.2d, v4.2d
  eor x7, x14, x20
  eor x17, x2, x17
  rax1 v7.2d, v4.2d, v3.2d
  eor x8, x30, x8
  eor x5, x9, x5
  rax1 v4.2d, v3.2d, v6.2d
  eor x20, x3, x6
  rax1 v6.2d, v6.2d, v5.2d
  eor x15, x14, x15
  eor x6, x2, x26
  rax1 v3.2d, v5.2d, v23.2d
  eor x26, x30, x12
  eor x12, x9, x29
  eor v5.16b, v4.16b, v29.16b
  eor x29, x3, x23
  xar v23.2d, v28.2d, v10.2d, #20
  eor x13, x14, x13
  eor x24, x2, x24
  xar v29.2d, v30.2d, v6.2d, #21
  eor x23, x30, x28
  eor x1, x9, x1
  xar v28.2d, v27.2d, v7.2d, #43
  eor x28, x3, x22
  eor x19, x14, x19
  xar v27.2d, v2.2d, v3.2d, #50
  ldr x30, [sp]
  bcax v2.16b, v5.16b, v29.16b, v23.16b
  eor x14, x2, x30
  ror x30, x16, #63
  bcax v30.16b, v23.16b, v28.16b, v29.16b
  ror x9, x25, #2
  ror x16, x21, #36
  bcax v29.16b, v29.16b, v27.16b, v28.16b
  ror x2, x10, #37
  ror x3, x14, #28
  bcax v28.16b, v28.16b, v5.16b, v27.16b
  ror x25, x27, #20
  bcax v27.16b, v27.16b, v23.16b, v5.16b
  ror x10, x11, #58
  ror x0, x0, #9
  xar v5.2d, v25.2d, v7.2d, #36
  ror x11, x7, #44
  ror x21, x17, #61
  xar v22.2d, v22.2d, v3.2d, #44
  ror x14, x8, #54
  xar v24.2d, v24.2d, v4.2d, #61
  ror x27, x5, #21
  ror x17, x20, #39
  xar v23.2d, v14.2d, v10.2d, #19
  ror x8, x15, #25
  ror x6, x6, #23
  xar v14.2d, v26.2d, v6.2d, #3
  ror x22, x26, #19
  ror x7, x12, #49
  bcax v26.16b, v5.16b, v24.16b, v22.16b
  ror x26, x29, #43
  bcax v25.16b, v22.16b, v23.16b, v24.16b
  ror x20, x13, #56
  ror x15, x24, #46
  bcax v24.16b, v24.16b, v14.16b, v23.16b
  ror x5, x23, #62
  ror x12, x1, #3
  bcax v23.16b, v23.16b, v5.16b, v14.16b
  ror x1, x28, #8
  ror x23, x19, #50
  bcax v22.16b, v14.16b, v22.16b, v5.16b
  bic x13, x27, x25
  xar v5.2d, v19.2d, v10.2d, #63
  bic x24, x26, x27
  bic x29, x23, x26
  xar v14.2d, v21.2d, v6.2d, #58
  eor x28, x27, x29
  bic x19, x4, x23
  xar v19.2d, v18.2d, v7.2d, #39
  eor x27, x26, x19
  xar v18.2d, v20.2d, v3.2d, #56
  bic x29, x25, x4
  eor x26, x23, x29
  xar v17.2d, v17.2d, v4.2d, #46
  eor x4, x4, x13
  eor x29, x25, x24
  bcax v21.16b, v5.16b, v19.16b, v14.16b
  bic x25, x21, x11
  bic x19, x22, x21
  bcax v20.16b, v14.16b, v18.16b, v19.16b
  bic x13, x12, x22
  bcax v19.16b, v19.16b, v17.16b, v18.16b
  eor x23, x21, x13
  bic x21, x16, x12
  bcax v18.16b, v18.16b, v5.16b, v17.16b
  eor x22, x22, x21
  bic x24, x11, x16
  bcax v17.16b, v17.16b, v14.16b, v5.16b
  eor x21, x12, x24
  eor x25, x16, x25
  xar v5.2d, v13.2d, v3.2d, #37
  eor x24, x11, x19
  xar v9.2d, v9.2d, v4.2d, #28
  bic x12, x17, x10
  bic x13, x20, x17
  xar v14.2d, v12.2d, v10.2d, #54
  bic x16, x15, x20
  eor x17, x17, x16
  xar v13.2d, v15.2d, v6.2d, #49
  bic x11, x30, x15
  xar v12.2d, v16.2d, v7.2d, #8
  eor x16, x20, x11
  bic x20, x10, x30
  bcax v16.16b, v5.16b, v14.16b, v9.16b
  eor x15, x15, x20
  eor x20, x30, x12
  bcax v15.16b, v9.16b, v13.16b, v14.16b
  eor x19, x10, x13
  bic x13, x14, x3
  bcax v14.16b, v14.16b, v12.16b, v13.16b
  bic x30, x7, x14
  bcax v13.16b, v13.16b, v5.16b, v12.16b
  bic x10, x1, x7
  eor x12, x14, x10
  bcax v12.16b, v12.16b, v9.16b, v5.16b
  bic x14, x2, x1
  eor x11, x7, x14
  xar v5.2d, v31.2d, v6.2d, #2
  bic x10, x3, x2
  eor x10, x1, x10
  xar v0.2d, v0.2d, v7.2d, #9
  eor x14, x2, x13
  xar v7.2d, v11.2d, v3.2d, #25
  eor x13, x3, x30
  ldr x1, [sp, #8]
  ldr q6, [x1, #32]
  xar v4.2d, v8.2d, v4.2d, #23
  ldr x3, [x1, #48]
  ldr x2, [x1, #56]
  add x7, x1, #64
  str x7, [sp, #8]
  xar v31.2d, v1.2d, v10.2d, #62
  bic x30, x8, x0
  bcax v11.16b, v5.16b, v7.16b, v0.16b
  bic x1, x6, x8
  bic x7, x5, x6
  bcax v10.16b, v0.16b, v4.16b, v7.16b
  eor x7, x8, x7
  bic x8, x9, x5
  bcax v9.16b, v7.16b, v31.16b, v4.16b
  eor x6, x6, x8
  bic x8, x0, x9
  bcax v8.16b, v4.16b, v5.16b, v31.16b
  eor x5, x5, x8
  bcax v7.16b, v31.16b, v0.16b, v5.16b
  eor x9, x9, x30
  eor x8, x0, x1
  eor v31.16b, v2.16b, v6.16b
  eor x30, x4, x3
  cbnz x2, Lfastpq_keccak_run3_apple_first
  ldp x0, x1, [sp, #16]
  ldp x4, x2, [sp, #48]
  zip2 v0.2d, v31.2d, v30.2d
  zip2 v1.2d, v29.2d, v28.2d
  zip2 v2.2d, v27.2d, v26.2d
  zip2 v3.2d, v25.2d, v24.2d
  zip2 v4.2d, v23.2d, v22.2d
  zip2 v5.2d, v21.2d, v20.2d
  add x2, x1, x2
  sub x4, x4, #1
  add x3, x1, #1792
  stp d31, d30, [x1]
  str x2, [sp, #24]
  add x2, x1, #896
  str x4, [sp, #48]
  stp q0, q1, [x2]
  stp q2, q3, [x2, #32]
  zip2 v0.2d, v19.2d, v18.2d
  zip2 v1.2d, v17.2d, v16.2d
  stp q4, q5, [x2, #64]
  zip2 v2.2d, v15.2d, v14.2d
  zip2 v3.2d, v13.2d, v12.2d
  stp d29, d28, [x1, #16]
  zip2 v4.2d, v11.2d, v10.2d
  stp d27, d26, [x1, #32]
  stp d25, d24, [x1, #48]
  stp d23, d22, [x1, #64]
  stp d21, d20, [x1, #80]
  stp d19, d18, [x1, #96]
  stp d17, d16, [x1, #112]
  stp d15, d14, [x1, #128]
  stp d13, d12, [x1, #144]
  str d11, [x1, #160]
  stp q0, q1, [x2, #96]
  stp q2, q3, [x2, #128]
  str d4, [x2, #160]
  cbz x4, Lfastpq_keccak_run3_apple_last
  stp x30, x29, [x3]
  stp x28, x27, [x3, #16]
  stp x26, x25, [x3, #32]
  stp x24, x23, [x3, #48]
  stp x22, x21, [x3, #64]
  stp x20, x19, [x3, #80]
  stp x17, x16, [x3, #96]
  stp x15, x14, [x3, #112]
  stp x13, x12, [x3, #128]
  stp x11, x10, [x3, #144]
  str x9, [x3, #160]
  b Lfastpq_keccak_run3_apple_block
Lfastpq_keccak_run3_apple_last:
  stp x30, x29, [x3]
  stp x28, x27, [x3, #16]
  stp x26, x25, [x3, #32]
  stp x24, x23, [x3, #48]
  stp x22, x21, [x3, #64]
  stp x20, x19, [x3, #80]
  stp x17, x16, [x3, #96]
  stp x15, x14, [x3, #112]
  stp x13, x12, [x3, #128]
  stp x11, x10, [x3, #144]
  str x9, [x3, #160]
  stp q31, q30, [x0, #208]
  stp q29, q28, [x0, #240]
  stp q27, q26, [x0, #272]
  stp q25, q24, [x0, #304]
  stp q23, q22, [x0, #336]
  stp q21, q20, [x0, #368]
  stp q19, q18, [x0, #400]
  stp q17, q16, [x0, #432]
  stp q15, q14, [x0, #464]
  stp q13, q12, [x0, #496]
  stp q11, q10, [x0, #528]
  stp q9, q8, [x0, #560]
  str q7, [x0, #592]
  stp x30, x29, [x0]
  stp x28, x27, [x0, #16]
  stp x26, x25, [x0, #32]
  stp x24, x23, [x0, #48]
  stp x22, x21, [x0, #64]
  stp x20, x19, [x0, #80]
  stp x17, x16, [x0, #96]
  stp x15, x14, [x0, #112]
  stp x13, x12, [x0, #128]
  stp x11, x10, [x0, #144]
  stp x9, x8, [x0, #160]
  stp x7, x6, [x0, #176]
  str x5, [x0, #192]
  str xzr, [sp]
  add sp, sp, #96
  .cfi_def_cfa 31, 160
  ldp x19, x20, [sp, #0]
  ldp x21, x22, [sp, #16]
  ldp x23, x24, [sp, #32]
  ldp x25, x26, [sp, #48]
  ldp x27, x28, [sp, #64]
  ldp x29, x30, [sp, #80]
  ldp d8, d9, [sp, #96]
  ldp d10, d11, [sp, #112]
  ldp d12, d13, [sp, #128]
  ldp d14, d15, [sp, #144]
  add sp, sp, #160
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
  .cfi_restore 76
  .cfi_restore 77
  .cfi_restore 78
  .cfi_restore 79
  ret
FASTP_END fastpq_keccak_run3_apple

FASTP_RODATA keccak_apple
  .p2align 6, 0
Lkeccak_apple_rounds10:
  .quad 0x0, 0x0, 0x0, 0x0, 0x1, 0x1, 0x1, 0x1
  .quad 0x8082, 0x8082, 0x1, 0x1, 0x800000000000808a, 0x800000000000808a, 0x1, 0x1
  .quad 0x8000000080008000, 0x8000000080008000, 0x1, 0x1, 0x808b, 0x808b, 0x1, 0x1
  .quad 0x80000001, 0x80000001, 0x1, 0x1, 0x8000000080008081, 0x8000000080008081, 0x1, 0x1
  .quad 0x8000000000008009, 0x8000000000008009, 0x1, 0x1, 0x8a, 0x8a, 0x1, 0x1
  .quad 0x88, 0x88, 0x1, 0x1, 0x80008009, 0x80008009, 0x1, 0x1
  .quad 0x8000000a, 0x8000000a, 0x1, 0x1, 0x8000808b, 0x8000808b, 0x1, 0x1
  .quad 0x800000000000008b, 0x800000000000008b, 0x1, 0x1, 0x8000000000008089, 0x8000000000008089, 0x1, 0x1
  .quad 0x8000000000008003, 0x8000000000008003, 0x1, 0x1, 0x8000000000008002, 0x8000000000008002, 0x1, 0x1
  .quad 0x8000000000000080, 0x8000000000000080, 0x1, 0x1, 0x800a, 0x800a, 0x1, 0x1
  .quad 0x800000008000000a, 0x800000008000000a, 0x1, 0x1, 0x8000000080008081, 0x8000000080008081, 0x1, 0x1
  .quad 0x8000000000008080, 0x8000000000008080, 0x1, 0x1, 0x80000001, 0x80000001, 0x1, 0x0
  .quad 0x8000000080008008, 0x8000000080008008, 0x0, 0x0
  .p2align 6, 0
Lkeccak_apple_rounds11:
  .quad 0x1, 0x1, 0x1, 0x1, 0x8082, 0x8082, 0x8082, 0x1
  .quad 0x800000000000808a, 0x800000000000808a, 0x800000000000808a, 0x1, 0x8000000080008000, 0x8000000080008000, 0x8000000080008000, 0x1
  .quad 0x808b, 0x808b, 0x808b, 0x1, 0x80000001, 0x80000001, 0x80000001, 0x1
  .quad 0x8000000080008081, 0x8000000080008081, 0x8000000080008081, 0x1, 0x8000000000008009, 0x8000000000008009, 0x8000000000008009, 0x1
  .quad 0x8a, 0x8a, 0x8a, 0x1, 0x88, 0x88, 0x88, 0x1
  .quad 0x80008009, 0x80008009, 0x80008009, 0x1, 0x8000000a, 0x8000000a, 0x8000000a, 0x1
  .quad 0x8000808b, 0x8000808b, 0x8000808b, 0x1, 0x800000000000008b, 0x800000000000008b, 0x800000000000008b, 0x1
  .quad 0x8000000000008089, 0x8000000000008089, 0x8000000000008089, 0x1, 0x8000000000008003, 0x8000000000008003, 0x8000000000008003, 0x1
  .quad 0x8000000000008002, 0x8000000000008002, 0x8000000000008002, 0x1, 0x8000000000000080, 0x8000000000000080, 0x8000000000000080, 0x1
  .quad 0x800a, 0x800a, 0x800a, 0x1, 0x800000008000000a, 0x800000008000000a, 0x800000008000000a, 0x1
  .quad 0x8000000080008081, 0x8000000080008081, 0x8000000080008081, 0x1, 0x8000000000008080, 0x8000000000008080, 0x8000000000008080, 0x1
  .quad 0x80000001, 0x80000001, 0x80000001, 0x1, 0x8000000080008008, 0x8000000080008008, 0x8000000080008008, 0x0
FASTP_TEXT
