#include "fastp_asm_a64.h"
/* Written by gen/main.py.
 * Entry and exit code for calls on secret data. */

FASTP_TEXT fastpq_edge_enter_dit
/* uint64_t enter(void): sets PSTATE.DIT and returns the value that it had. */
  .p2align 6
FASTP_LOCAL fastpq_edge_enter_dit
  mrs x0, s3_3_c4_c2_5
  .inst 0xd503415f // msr dit, #1
  dsb nsh
  isb
  ret
FASTP_END fastpq_edge_enter_dit

FASTP_TEXT fastpq_edge_enter_dit_sb
/* uint64_t enter(void): sets PSTATE.DIT and returns the value that it had. */
  .p2align 6
FASTP_LOCAL fastpq_edge_enter_dit_sb
  mrs x0, s3_3_c4_c2_5
  .inst 0xd503415f // msr dit, #1
  .inst 0xd50330ff // sb
  ret
FASTP_END fastpq_edge_enter_dit_sb

FASTP_TEXT fastpq_edge_leave_dit
/* int leave(uint64_t saved, int result): restores PSTATE.DIT, clears the caller-saved registers,
 * and returns result. */
  .p2align 6
FASTP_LOCAL fastpq_edge_leave_dit
  msr s3_3_c4_c2_5, x0
  msr fpsr, xzr
  mov w0, w1
  movi v0.2d, #0
  movi v1.2d, #0
  movi v2.2d, #0
  movi v3.2d, #0
  movi v4.2d, #0
  movi v5.2d, #0
  movi v6.2d, #0
  movi v7.2d, #0
  movi v16.2d, #0
  movi v17.2d, #0
  movi v18.2d, #0
  movi v19.2d, #0
  movi v20.2d, #0
  movi v21.2d, #0
  movi v22.2d, #0
  movi v23.2d, #0
  movi v24.2d, #0
  movi v25.2d, #0
  movi v26.2d, #0
  movi v27.2d, #0
  movi v28.2d, #0
  movi v29.2d, #0
  movi v30.2d, #0
  movi v31.2d, #0
  movz x1, #0
  movz x2, #0
  movz x3, #0
  movz x4, #0
  movz x5, #0
  movz x6, #0
  movz x7, #0
  movz x8, #0
  movz x9, #0
  movz x10, #0
  movz x11, #0
  movz x12, #0
  movz x13, #0
  movz x14, #0
  movz x15, #0
  movz x16, #0
  movz x17, #0
  cmp x1, #0
  ret
FASTP_END fastpq_edge_leave_dit

FASTP_TEXT fastpq_edge_leave_neon
/* int leave(uint64_t saved, int result): clears the caller-saved registers,
 * and returns result. */
  .p2align 6
FASTP_LOCAL fastpq_edge_leave_neon
  msr fpsr, xzr
  mov w0, w1
  movi v0.2d, #0
  movi v1.2d, #0
  movi v2.2d, #0
  movi v3.2d, #0
  movi v4.2d, #0
  movi v5.2d, #0
  movi v6.2d, #0
  movi v7.2d, #0
  movi v16.2d, #0
  movi v17.2d, #0
  movi v18.2d, #0
  movi v19.2d, #0
  movi v20.2d, #0
  movi v21.2d, #0
  movi v22.2d, #0
  movi v23.2d, #0
  movi v24.2d, #0
  movi v25.2d, #0
  movi v26.2d, #0
  movi v27.2d, #0
  movi v28.2d, #0
  movi v29.2d, #0
  movi v30.2d, #0
  movi v31.2d, #0
  movz x1, #0
  movz x2, #0
  movz x3, #0
  movz x4, #0
  movz x5, #0
  movz x6, #0
  movz x7, #0
  movz x8, #0
  movz x9, #0
  movz x10, #0
  movz x11, #0
  movz x12, #0
  movz x13, #0
  movz x14, #0
  movz x15, #0
  movz x16, #0
  movz x17, #0
  cmp x1, #0
  ret
FASTP_END fastpq_edge_leave_neon

FASTP_TEXT fastpq_edge_wipe_neon
/* void wipe(void *p, size_t bytes): p and bytes are multiples of 64, bytes > 0. */
  .p2align 6
FASTP_LOCAL fastpq_edge_wipe_neon
  movi v0.2d, #0
  .p2align 4
Lfastpq_edge_wipe_neon_more:
  stp q0, q0, [x0, #32]
  stp q0, q0, [x0], #64
  subs x1, x1, #64
  b.ne Lfastpq_edge_wipe_neon_more
  ret
FASTP_END fastpq_edge_wipe_neon

FASTP_TEXT fastpq_edge_copy_neon
/* void copy(void *to, const void *from, size_t bytes): bytes >= 32; to may lie 32 or more below from. */
  .p2align 6
FASTP_LOCAL fastpq_edge_copy_neon
  add x3, x1, x2
  ldp q0, q1, [x3, #-32]
  add x3, x0, x2
Lfastpq_edge_copy_neon_more:
  ldp q2, q3, [x1], #32
  sub x2, x2, #32
  stp q2, q3, [x0], #32
  cmp x2, #32
  b.hi Lfastpq_edge_copy_neon_more
  stp q0, q1, [x3, #-32]
  ret
FASTP_END fastpq_edge_copy_neon

FASTP_TEXT
