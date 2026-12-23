/* Assembler macros for the AArch64 files, selected by object format. Included on the first line of every file in aarch64/;
 * where no C preprocessor runs, prepend the matching .inc file to the .S source instead. */
#if defined(__AARCH64EB__) || defined(__ILP32__)
#error "the assembly is for little-endian AArch64 with pointers of 64 bits"
#endif
#if defined(__APPLE__)
#include "fastp_a64_macho.inc"
#else
#include "fastp_a64_elf.inc"
/* Every function begins with a landing pad (bti c), so the code is compatible with branch target identification. The note
 * is emitted here, not in the .inc file, because a compiler may include that file in an object with code lacking landing pads. */
.ifndef fastp_note_seen
.set fastp_note_seen, 1
.pushsection .note.gnu.property,"a",%note
.p2align 3
.long 4, 16, 5
.asciz "GNU"
.long 0xc0000000, 4, 1, 0
.popsection
.endif
#endif
