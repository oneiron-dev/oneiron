/* Assembler macros for the ELF object format. The generated assembly files use no other macros.
 * GNU as and LLVM both read this file; it needs no C preprocessor. */
.ifndef fastp_prelude_seen
.set fastp_prelude_seen, 1

.macro FASTP_TEXT name=fastp
  .section .text.\name,"ax",@progbits
.endm
.macro FASTP_RODATA name=fastp
  .section .rodata.\name,"a",@progbits
.endm
/* A function called from the library's C code; it is hidden, so a shared library does not export it. */
.macro FASTP_LOCAL name
  .globl \name
  .hidden \name
  .type \name,@function
\name:
  .cfi_startproc
  endbr64
.ifdef fastp_fence
  lfence
.endif
.endm
/* A function that only this file calls. */
.macro FASTP_STATIC name
  .type \name,@function
\name:
  .cfi_startproc
.endm
.macro FASTP_END name
  .cfi_endproc
  .size \name,.-\name
.endm

/* The stack need not be executable. */
.pushsection .note.GNU-stack,"",@progbits
.popsection
.endif
