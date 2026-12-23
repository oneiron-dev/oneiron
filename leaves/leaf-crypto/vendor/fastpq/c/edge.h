/* Selects the assembly for the platform, and declares the entry and exit code of calls on secret data. */
#ifndef FASTPQ_EDGE_H
#define FASTPQ_EDGE_H
#include <stddef.h>
#include <stdint.h>

#if defined(__LP64__) && (defined(__ELF__) || defined(__APPLE__)) && !defined(FASTPQ_NO_ASM)
#if defined(__x86_64__)
#define FASTPQ_X86
#elif defined(__AARCH64EL__)
#define FASTPQ_ARM
#endif
#endif

/* An x86-64 target is enclosed in WITH_AVX2 and END_AVX2, so that the compiler emits VEX instructions, which have no false dependency
 * on the upper register halves that the assembly leaves in use. */
#ifdef __clang__
#define WITH_AVX2 _Pragma("clang attribute push(__attribute__((target(\"avx2,bmi,bmi2,popcnt\"))), apply_to = function)")
#define END_AVX2 _Pragma("clang attribute pop")
#else
#define WITH_AVX2 _Pragma("GCC target(\"avx2,bmi,bmi2,popcnt\")")
#define END_AVX2
#endif

/* T(name) is the function of the target being compiled. */
#define T(name) T_(TARGET, name)
#define T_(target, name) T__(target, name)
#define T__(target, name) fastpq_##name##_##target

/* MADE_PUBLIC marks bytes derived from secrets that may be revealed from here on. The taint tests define the function.
 * PUBLIC_OUTCOME is a test of which only the outcome may be revealed; v is a spare variable. PUBLIC_IF_ACCEPTED names what the
 * signature shows if this attempt is accepted, and what stays secret until then. */
#ifdef FASTPQ_TAINT
void fastpq_made_public(const void *p, size_t bytes);
#define MADE_PUBLIC(p, bytes) fastpq_made_public(p, bytes)
#define PUBLIC_OUTCOME(v, test) (v = test, fastpq_made_public(&v, sizeof v), v)
#else
#define MADE_PUBLIC(p, bytes) ((void)0)
#define PUBLIC_OUTCOME(v, test) test
#endif
#define PUBLIC_IF_ACCEPTED(p, bytes) ((void)0)

/* enter sets the data-independent timing mode (MXCSR or DIT) and returns the previous mode. leave restores it, clears the
 * caller-saved registers and returns result. It leaves the floating-point exception flags all set on x86-64 and all clear
 * on AArch64. */
uint64_t fastpq_edge_enter_x86(void), fastpq_edge_enter_dit(void), fastpq_edge_enter_dit_sb(void);
int fastpq_edge_leave_avx2(uint64_t saved, int result), fastpq_edge_leave_avx512(uint64_t saved, int result);
int fastpq_edge_leave_sse2(uint64_t saved, int result);
int fastpq_edge_leave_dit(uint64_t saved, int result), fastpq_edge_leave_neon(uint64_t saved, int result);

/* wipe clears memory; p and bytes are multiples of 64, and bytes is nonzero. */
void fastpq_edge_wipe_avx2(void *p, size_t bytes), fastpq_edge_wipe_avx512(void *p, size_t bytes);
void fastpq_edge_wipe_neon(void *p, size_t bytes), fastpq_edge_wipe_portable(void *p, size_t bytes);
void fastpq_edge_clear_portable(size_t kib); /* that many KiB of stack below the caller */

/* copy is used for secrets, since a compiler's memcpy may leave a second copy on the stack. bytes >= 32; the buffers may overlap if to <= from - 32. */
void fastpq_edge_copy_avx2(void *to, const void *from, size_t bytes), fastpq_edge_copy_neon(void *to, const void *from, size_t bytes);
#endif
