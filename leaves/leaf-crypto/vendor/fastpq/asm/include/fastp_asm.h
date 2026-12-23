/* Selects the assembler macros for the object format. Included on the first line of every .S file;
 * where no C preprocessor runs, prepend the matching .inc file to the .S text instead. The macros are those of note 000002,
 * with the same names, because the same parser reads the text into the proofs. */
#ifdef __ILP32__
#error "the assembly is for pointers of 64 bits"
#endif
#ifdef FASTP_FENCE /* lfence before each routine uses the addresses passed in by compiled code (ELF; for Zen 3 and 4) */
.set fastp_fence, 1
#endif
#if defined(__APPLE__)
#include "fastp_macho.inc"
#else
#include "fastp_elf.inc"
/* The code supports indirect branch tracking and shadow stacks; this GNU property note declares that.
 * It is emitted here and not in the .inc file, which may be prepended to compiled code that has no landing pads. */
.ifndef fastp_note_seen
.set fastp_note_seen, 1
.pushsection .note.gnu.property,"a",@note
.p2align 3
.long 4, 16, 5
.asciz "GNU"
.long 0xc0000002, 4, 3, 0
.popsection
.endif
#endif
