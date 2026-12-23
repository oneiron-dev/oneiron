/* Assembler macros for the ELF object format on AArch64. The assembly files use no other macros.
 * GNU as and LLVM both read this file; it needs no C preprocessor. */
.ifndef fastp_prelude_seen
.set fastp_prelude_seen, 1

.macro FASTP_TEXT name=fastp
  .section .text.\name,"ax",%progbits
.endm
.macro FASTP_RODATA name=fastp
  .section .rodata.\name,"a",%progbits
.endm
/* A function called from the library's C code; it is hidden, so a shared library does not export it. */
.macro FASTP_LOCAL name
  .globl \name
  .hidden \name
  .type \name,%function
\name:
  .cfi_startproc
  hint #34
.endm
/* A function that only this file calls. A linker veneer may branch to it through x16, hence the BTI landing pad;
 * the nops after the pad hide most of its cost on Neoverse V1. */
.macro FASTP_STATIC name
  .type \name,%function
\name:
  .cfi_startproc
  hint #34
  .rept 7
  nop
  .endr
.endm
.macro FASTP_END name
  .cfi_endproc
  .size \name,.-\name
.endm
/* Loads the address of a symbol into reg. */
.macro FASTP_ADR reg, name
  adrp \reg, \name
  add \reg, \reg, :lo12:\name
.endm

/* The stack need not be executable. */
.pushsection .note.GNU-stack,"",%progbits
.popsection
.endif
