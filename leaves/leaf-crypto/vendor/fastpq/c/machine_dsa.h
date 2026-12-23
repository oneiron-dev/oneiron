/* The routines of ML-DSA. q = 8380417. A target names a family of symbols for each group of routines (see the end of this
 * file); the default is the portable C of dsa_portable.c and dsa_sample_portable.c. N is 44, 65 or 87.
 *
 * Types. poly: 256 words in the order of FIPS 204; the matrix is of this type, with L consecutive entries per row. The
 * layout of the others is target-specific, so the routines that write and read one are replaced together:
 *   hat     an NTT as the right operand of a product               ntt_small mask_ntt z_ntt | key_row commit_row verify_row
 *   low     the low part of w, later minus c s2                    commit_row | r0 | hint
 *   window  s1 or s2, to be multiplied by c                        windows | aim z r0
 *   tail    t0 (signing) or t1 (verification), or c for these      prepare_t0 hint_c | hint;  prepare_t1 verify_c | verify_row
 * All are aligned to 64 bytes, and so is scratch, which holds nothing between calls. Byte strings have any alignment.
 * Buffers marked + lie in the work area: up to 64 bytes after their end may be read (inputs) or overwritten (outputs).
 * No other byte outside a buffer is accessed, and buffers do not overlap.
 *
 * The challenge is a list of tau offsets: 256 - i for +X^i and 512 - i for -X^i, in any order. In the bytes -s, s, -s the
 * 256 entries from an offset are the product of that term with s. aim and hint_c turn the list into addresses in the first
 * window or tail of an array, and a routine is given the distance in bytes (further) to its own. verify_c computes the NTT
 * of c, up to a constant factor, and keeps the address of t1 for verify_row. The challenge is public, like all inputs of the routines marked public;
 * the samplers reveal which candidates they reject. */
#ifndef FASTPQ_MACHINE_DSA_H
#define FASTPQ_MACHINE_DSA_H
#include <stddef.h>
#include <stdint.h>

enum { DSA_Q = 8380417, DSA_SCRATCH = 4096 };
typedef struct { _Alignas(64) int32_t c[256]; } dsa_poly, dsa_hat, dsa_low;
typedef struct { _Alignas(64) uint8_t b[832]; } dsa_window;
typedef struct { _Alignas(64) uint8_t b[1600]; } dsa_tail;
typedef struct { _Alignas(64) const uint8_t *at[64]; } dsa_aimed;

/* Samplers append to the first count entries, stop at 256 and return the new count (at most 256). */
/* RejNTTPoly on blocks * 168 bytes+: values below q to a+. Public. */
typedef size_t dsa_sample_f(int32_t *a, const uint8_t *bytes, size_t blocks, size_t count);
/* RejBoundedPoly on 136 bytes+: values in [-eta, eta] to s+. eta2, eta4. */
typedef size_t dsa_eta_f(int8_t *s, const uint8_t *bytes, size_t count);
/* SampleInBall on len bytes, a multiple of 8: tau offsets (64 entries may be written); 0 if the bytes do not suffice. Public. */
typedef size_t dsa_challenge_f(uint16_t *offsets, const uint8_t *bytes, size_t len, size_t tau);

/* BitPack(s, eta, eta), 96 or 128 bytes, of s+ in range. pack_eta2, pack_eta4. */
typedef void dsa_pack_eta_f(uint8_t *out, const int8_t *s);
/* The NTT of s+, |s| <= 4. */
typedef void dsa_ntt_small_f(dsa_hat *out, const int8_t *s, void *scratch);
/* t = NTT^-1(a[0..L) . s[0..L)) + s2; Power2Round; t1 in 320 bytes, BitPack(t0) in 416. key_rowN. */
typedef void dsa_key_row_f(uint8_t *t1, uint8_t *t0, const dsa_poly *a, const dsa_hat *s, const int8_t *s2, void *scratch);

/* From BitPack(s, eta, eta); nonzero if an entry is out of range. windows2, windows4. */
typedef size_t dsa_windows_f(dsa_window *out, const uint8_t *packed, void *scratch);
/* The NTT of BitUnpack(mask+, gamma1 - 1, gamma1), 576 or 640 bytes. mask_ntt17, mask_ntt19. */
typedef void dsa_mask_ntt_f(dsa_hat *out, const uint8_t *mask, void *scratch);
/* w = NTT^-1(a . y); Decompose; w1Encode of this row to w1+ (192 or 128 bytes). commit_rowN. */
typedef void dsa_commit_row_f(uint8_t *w1, dsa_low *low, const dsa_poly *a, const dsa_hat *y, void *scratch);
/* The addresses of the tau terms in s[0]. Public. aimN. */
typedef void dsa_aim_f(dsa_aimed *out, const uint16_t *offsets, const dsa_window *s);
/* low -= c s2; nonzero if an entry has |.| >= gamma2 - beta. As |c s2| <= beta, this is the test of Algorithm 7 on
 * LowBits(w - c s2), and if it passes, HighBits(w - c s2) = w1. r0_N. */
typedef size_t dsa_r0_f(dsa_low *low, const dsa_aimed *c, size_t further, void *scratch);
/* z = y + c s1, packed like the mask to out+; nonzero if an entry has |.| >= gamma1 - beta (out is then arbitrary). z_N. */
typedef size_t dsa_z_f(uint8_t *out, const uint8_t *mask, const dsa_aimed *c, size_t further, void *scratch);
/* prepare_t0: from the 416 bytes of t0. hint_cN: c, for the array of tails at t, which need not be written yet. */
typedef void dsa_prepare_f(dsa_tail *out, const uint8_t *packed, void *scratch);
typedef void dsa_ready_c_f(dsa_tail *out, const uint16_t *offsets, const dsa_tail *t, void *scratch);
/* With low accepted by r0 and x = low + c t0: bit i of the 32 bytes is 1 if x > gamma2, x < -gamma2, or x = -gamma2 and
 * w1 != 0. This is MakeHint: w - c s2 + c t0 = 2 gamma2 w1 + x has high part w1 for x in (-gamma2, gamma2], and for
 * w1 = 0 also at -gamma2, since Decompose maps the top value to 0. Returns the number of ones, plus 1024 if an entry of c t0 has |.| >= gamma2 (possible for N = 44 only). hintN. */
typedef size_t dsa_hint_f(uint8_t *bits, const dsa_low *low, const uint8_t *w1, size_t further, const dsa_tail *c, void *scratch);

/* Public: the NTT of z from the signature (no overrun); nonzero if an entry has |.| >= gamma1 - beta. z_nttN. */
typedef size_t dsa_z_ntt_f(dsa_hat *out, const uint8_t *packed, void *scratch);
/* Public: prepare_t1 (a dsa_prepare_f, from 320 bytes), verify_cN (as hint_c; terms holds the 256 coefficients of c as bytes, aligned to 64), and
 * w = NTT^-1(a . z) - c t1 2^13; UseHint with the 32 bytes that w1+ holds on entry; w1Encode to w1+. verify_rowN. */
typedef void dsa_verify_c_f(dsa_tail *out, const uint16_t *offsets, const dsa_tail *t, void *scratch, const int8_t *terms);
typedef void dsa_verify_row_f(uint8_t *w1, const dsa_poly *a, const dsa_hat *z, size_t further, const dsa_tail *c, void *scratch);

/* A target whose vector code leaves the general registers idle has _with variants and defines DSA_CARRY. They also do a
 * job: absorb 136 bytes at in into the lone state s and write 168 bytes of the result to out. */
typedef struct { uint64_t *s; const uint8_t *in; uint8_t *out; } dsa_job;
typedef void dsa_mask_ntt_with_f(dsa_hat *out, const uint8_t *mask, void *scratch, uint64_t *s, const uint8_t *in, uint8_t *jout);
typedef void dsa_commit_row_with_f(uint8_t *w1, dsa_low *low, const dsa_poly *a, const dsa_hat *y, void *scratch, uint64_t *s, const uint8_t *in, uint8_t *jout);

/* Declares the routines of a target: DSA_DECLARE(avx2) gives fastpq_dsa_sample_avx2 and so on. */
#define DSA_SETS(type, name, T) type fastpq_dsa_##name##44_##T, fastpq_dsa_##name##65_##T, fastpq_dsa_##name##87_##T;
#define DSA_DECLARE(T)                                                                                        \
  dsa_sample_f fastpq_dsa_sample_##T;                                                                         \
  dsa_eta_f fastpq_dsa_eta2_##T, fastpq_dsa_eta4_##T;                                                         \
  dsa_challenge_f fastpq_dsa_challenge_##T;                                                                   \
  dsa_pack_eta_f fastpq_dsa_pack_eta2_##T, fastpq_dsa_pack_eta4_##T;                                          \
  dsa_ntt_small_f fastpq_dsa_ntt_small_##T;                                                                   \
  dsa_windows_f fastpq_dsa_windows2_##T, fastpq_dsa_windows4_##T;                                             \
  dsa_mask_ntt_f fastpq_dsa_mask_ntt17_##T, fastpq_dsa_mask_ntt19_##T;                                        \
  dsa_mask_ntt_with_f fastpq_dsa_mask_ntt17_with_##T, fastpq_dsa_mask_ntt19_with_##T;                         \
  dsa_commit_row_with_f fastpq_dsa_commit_row44_with_##T, fastpq_dsa_commit_row65_with_##T, fastpq_dsa_commit_row87_with_##T; \
  dsa_prepare_f fastpq_dsa_prepare_t0_##T, fastpq_dsa_prepare_t1_##T;                                         \
  DSA_SETS(dsa_key_row_f, key_row, T) DSA_SETS(dsa_commit_row_f, commit_row, T) DSA_SETS(dsa_r0_f, r0_, T)    \
  DSA_SETS(dsa_aim_f, aim, T) DSA_SETS(dsa_z_f, z_, T) DSA_SETS(dsa_ready_c_f, hint_c, T) DSA_SETS(dsa_hint_f, hint, T)                   \
  DSA_SETS(dsa_z_ntt_f, z_ntt, T) DSA_SETS(dsa_verify_c_f, verify_c, T) DSA_SETS(dsa_verify_row_f, verify_row, T)

/* A target names its families: #define DSA_SAMPLE avx2, and so on. DSA(family, name) is then the symbol. */
#ifndef DSA_SAMPLE /* sample */
#define DSA_SAMPLE portable
#endif
#ifndef DSA_ETA /* eta, pack_eta */
#define DSA_ETA portable
#endif
#ifndef DSA_CHALLENGE /* challenge */
#define DSA_CHALLENGE portable
#endif
#ifndef DSA_RING /* all others */
#define DSA_RING portable
#endif
#define DSA_PASTE(name, T) fastpq_dsa_##name##_##T
#define DSA_NAME(name, T) DSA_PASTE(name, T)
#define DSA(family, name) DSA_NAME(name, DSA_##family)
DSA_DECLARE(portable)
#ifdef DSA_TARGETS
DSA_TARGETS
#endif
#endif
