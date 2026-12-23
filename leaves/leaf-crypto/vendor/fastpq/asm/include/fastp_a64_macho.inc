/* Assembler macros for the Mach-O object format on AArch64. The assembly files use no macros other than these.
 * This file is written for LLVM's assembler and needs no C preprocessor. */
.ifndef fastp_prelude_seen
.set fastp_prelude_seen, 1

.macro FASTP_TEXT name=fastp
  .section __TEXT,__text,regular,pure_instructions
.endm
.macro FASTP_RODATA name=fastp
  .section __TEXT,__const
.endm
/* C code refers to the symbol with a leading underscore; the assembly files call each other by the name without it. */
.macro FASTP_LOCAL name
  .globl _\name
  .private_extern _\name
  .globl \name
  .private_extern \name
_\name:
  .alt_entry \name
\name:
  .cfi_startproc
  hint #34
.endm
.macro FASTP_STATIC name
  .alt_entry \name
\name:
  .cfi_startproc
  hint #34
  .rept 7
  nop
  .endr
.endm
.macro FASTP_END name
  .cfi_endproc
.endm
.macro FASTP_ADR reg, name
  adrp \reg, \name@PAGE
  add \reg, \reg, \name@PAGEOFF
.endm
/* Apple's A7 to A9 may execute movi vN.2d, #0 incorrectly. For them the assembler emits movi vN.16b, #0 and warns at each line; this macro emits that form for all cores, without warnings. */
.irp n,0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23,24,25,26,27,28,29,30,31
.set Lfastp_v\n\().2d, \n
.endr
.macro movi d, i:vararg
.ifc \i,#0
.ifdef Lfastp_\d
  .inst 0x4f00e400 + Lfastp_\d
  .exitm
.endif
.endif
  MOVI \d, \i
.endm
/* Place a label at the start of each section so that no section begins with an alternate entry (.alt_entry) of an atom. */
.section __TEXT,__const
l_fastp_const:
.section __TEXT,__text,regular,pure_instructions
l_fastp_text:
.endif
