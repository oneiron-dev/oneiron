/* Assembler macros for the Mach-O object format. The assembly files use no other macros.
 * LLVM's assembler reads this file; it needs no C preprocessor. */
.ifndef fastp_prelude_seen
.set fastp_prelude_seen, 1

.macro FASTP_TEXT name=fastp
  .section __TEXT,__text,regular,pure_instructions
.endm
.macro FASTP_RODATA name=fastp
  .section __TEXT,__const
.endm
/* C sees each name with a leading underscore; the assembly files call each other by the name without it. */
.macro FASTP_LOCAL name
  .globl _\name
  .private_extern _\name
  .globl \name
  .private_extern \name
_\name:
  .alt_entry \name
\name:
  .cfi_startproc
  endbr64
.endm
.macro FASTP_STATIC name
  .alt_entry \name
\name:
  .cfi_startproc
.endm
.macro FASTP_END name
  .cfi_endproc
.endm
/* Only FASTP_LOCAL starts an atom that the linker may move or dead-strip; the labels below keep other entries off section starts. */
  .section __TEXT,__const
l_fastp_const:
  .section __TEXT,__text,regular,pure_instructions
l_fastp_text:
.endif
