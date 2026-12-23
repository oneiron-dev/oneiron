/* The routines called by the top-level code. A target defines the short names, such as kem_sample, as its symbols or as short
 * sequences of calls, specified in keccak_*.h and kem_*.h. Names it leaves undefined default to portable C (pool.h, kem.h).
 *
 * Byte strings have any alignment; everything else is aligned to 64 bytes. No two arguments overlap. */
#ifndef FASTPQ_MACHINE_H
#define FASTPQ_MACHINE_H
#include <stddef.h>
#include <stdint.h>

#define JOIN_(a, b) a##b
#define JOIN(a, b) JOIN_(a, b)
#define INLINE static inline __attribute__((always_inline))
/* n, hidden from the optimizer. A mask computed by a shift by opaque(31), or by an and with opaque(1), is not recognized as the
 * result of a comparison, which compilers turn into a branch on some cores. Loops are still vectorized. */
INLINE int opaque(int n) {
  __asm__("" : "+r"(n));
  return n;
}
#define SHARED static __attribute__((noinline, unused))

/* Keccak. A pool has W slots; word i of slot j is s[POOL_WORD(i, j)], which is i * W + j unless the target says otherwise.
 * s has 32 W words: those beyond the slots are scratch, and may hold secrets afterwards.
 *
 * seedA_R     reinitializes the slots whose bit is set in mask: A words of seed, then the word tail[j], the last bit of a block
 *             of R bytes set, all else zero. Other slots are unchanged. tail has W words below 2^63.
 * clear       zeroes the slots in mask.
 * runN        count times (1 to 5): XORs 136 bytes at in0 into slot 0 and, for N > 1, at in1 into slot 1, permutes slots 0 to
 *             N - 1, writes the first 168 bytes of slot j to out + j * STRIDE; then in0 and in1 advance by 136, out by
 *             step (136 or 168). To absorb nothing the caller passes zeros. Slots from N on and their output are unchanged.
 * chain1, 2   count times (1 to 12): XORs 136 bytes at in0 (and in1) into slot 0 (and 1) and permutes; then writes
 *             64 bytes of slot j to out + j * STRIDE. Slots up to the target's narrowest width may be overwritten.
 * one         permutes a lone state of 25 words. one136 and one168 absorb count blocks (1 to 12). */
#define STRIDE 896
#define KECCAK_SEED(name) void name(uint64_t *s, size_t mask, const uint8_t *seed, const uint64_t *tail)
#define KECCAK_RUN(name) void name(uint64_t *s, uint8_t *out, const uint8_t *in0, const uint8_t *in1, size_t count, size_t step)
#define KECCAK_DECLARE(t)                                                                                     \
  KECCAK_SEED(fastpq_keccak_seed4_72_##t);                                                                    \
  KECCAK_SEED(fastpq_keccak_seed4_136_##t);                                                                   \
  KECCAK_SEED(fastpq_keccak_seed4_168_##t);                                                                   \
  KECCAK_SEED(fastpq_keccak_seed8_72_##t);                                                                    \
  KECCAK_SEED(fastpq_keccak_seed8_136_##t);                                                                   \
  void fastpq_keccak_clear_##t(uint64_t *s, size_t mask);                                                   \
  KECCAK_RUN(fastpq_keccak_run1_##t);                                                                         \
  KECCAK_RUN(fastpq_keccak_run2_##t);                                                                         \
  KECCAK_RUN(fastpq_keccak_run3_##t);                                                                         \
  KECCAK_RUN(fastpq_keccak_run4_##t);                                                                         \
  KECCAK_RUN(fastpq_keccak_run8_##t);                                                                         \
  void fastpq_keccak_chain1_##t(uint64_t *s, uint8_t *out, const uint8_t *in0, size_t count);                 \
  void fastpq_keccak_chain2_##t(uint64_t *s, uint8_t *out, const uint8_t *in0, const uint8_t *in1, size_t count); \
  void fastpq_keccak_one_##t(uint64_t s[25]);                                                                 \
  void fastpq_keccak_one136_##t(uint64_t s[25], const uint8_t *in, size_t count);                             \
  void fastpq_keccak_one168_##t(uint64_t s[25], const uint8_t *in, size_t count);
KECCAK_DECLARE(portable) /* only one, one136 and one168 exist; pool.h builds the others for any W */

/* ML-KEM, q = 3329. A polynomial is 256 words in the order of FIPS 203, followed by 32 spare words. A factor is the
 * NTT of a polynomial as the right operand of a product, in a target-specific form. Results are congruent to the stated
 * values modulo q. HAT is the target's KEM_HAT_BOUND, tmp is two polynomials of scratch, and the row of a and b is the sum of
 * a[i] * b[i], i < K, for 0 <= a < 4096.
 *
 * sample           Algorithm 7 on blocks * 168 bytes, appending to a that has count < 256 words; returns the new count, at
 *                  most 256. Reads up to 64 bytes more and writes to the spare words. Public data.
 * noise_nttE       Algorithm 9 of Algorithm 8 on 64 E bytes; |a| <= HAT. Up to 32 bytes beyond the noise may be read.
 * noise_prepareE   the same, as a factor.
 * prepare          the factor of a, for |a| <= HAT.
 * pack12           ByteEncode12 of a mod q, for |a| <= HAT.
 * unpack12         the 12-bit values, unreduced; returns nonzero if one is q or more, in constant time.
 * key_rowK         ByteEncode12 of e + the sum of a[i * K] * b[i] mod q, for 0 <= a < q and |e| <= HAT.
 * encrypt_uK       ByteEncode of Compress, by d_u, of NTT^-1 of the row plus Algorithm 8 of 128 bytes of noise.
 * encrypt_vK       the same by d_v, with Decompress1 of m added.
 * expand_prepareD  the factor of the NTT of Decompress of ByteDecode, from 32 D bytes.
 * decryptK         ByteEncode1 of Compress1 of Decompress(ByteDecode(v)) minus NTT^-1 of the row.
 * selectK          key if the ciphertexts c and c2 are equal, else other; 32 bytes.
 *
 * With KEM_KEY_FACTOR a prepared key holds s as factors of words below 4096, and decryptK also takes these with the results
 * of expand_nttD, the NTT itself, as a. With KEM_WITH there are encrypt_uK_with, encrypt_vK_with and decryptK_with, which
 * also absorb the 136 bytes of block into the 25 words at state + 26; the 26 words at state are scratch. */
typedef struct { _Alignas(64) int16_t c[288]; } kem_poly;
typedef struct { _Alignas(64) int16_t c[512]; } kem_factor;
#define KEM_LONE uint64_t *state, const uint8_t *block
#define KEM_DECLARE_E(t, e)                                                                  \
  void fastpq_kem_noise_ntt##e##_##t(kem_poly *a, const uint8_t *bytes, kem_poly *tmp);      \
  void fastpq_kem_noise_prepare##e##_##t(kem_factor *b, const uint8_t *bytes, kem_poly *tmp);
#define KEM_DECLARE_D(t, du)                                                                                         \
  void fastpq_kem_expand_ntt##du##_##t(kem_poly *a, const uint8_t *bytes, kem_poly *tmp);                            \
  void fastpq_kem_expand_prepare##du##_##t(kem_factor *b, const uint8_t *bytes, kem_poly *tmp);
#define KEM_DECLARE_K(t, k)                                                                                          \
  void fastpq_kem_key_row##k##_##t(uint8_t bytes[384], const kem_poly *a, const kem_factor *b, const kem_poly *e);   \
  void fastpq_kem_select##k##_##t(uint8_t out[32], const uint8_t key[32], const uint8_t other[32], const uint8_t *c, \
                                  const uint8_t *c2);                                                                \
  void fastpq_kem_encrypt_u##k##_##t(uint8_t *bytes, const kem_poly *a, const kem_factor *b, const uint8_t noise[128], \
                                     kem_poly *tmp);                                                                 \
  void fastpq_kem_encrypt_v##k##_##t(uint8_t *bytes, const kem_poly *a, const kem_factor *b, const uint8_t noise[128], \
                                     const uint8_t m[32], kem_poly *tmp);                                            \
  void fastpq_kem_decrypt##k##_##t(uint8_t m[32], const kem_poly *a, const kem_factor *b, const uint8_t *v, kem_poly *tmp);
#define KEM_DECLARE(t)                                                                                \
  size_t fastpq_kem_sample_##t(kem_poly *a, const uint8_t *bytes, size_t blocks, size_t count);     \
  void fastpq_kem_prepare_##t(kem_factor *b, const kem_poly *a);                                      \
  void fastpq_kem_pack12_##t(uint8_t bytes[384], const kem_poly *a);                                  \
  size_t fastpq_kem_unpack12_##t(kem_poly *a, const uint8_t bytes[384]);                            \
  KEM_DECLARE_E(t, 2) KEM_DECLARE_E(t, 3) KEM_DECLARE_D(t, 10) KEM_DECLARE_D(t, 11)                   \
  KEM_DECLARE_K(t, 2) KEM_DECLARE_K(t, 3) KEM_DECLARE_K(t, 4)
KEM_DECLARE(portable) /* except expand_ntt, which is part of expand_prepare */

#endif
