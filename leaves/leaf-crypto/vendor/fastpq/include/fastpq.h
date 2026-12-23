/* ML-KEM (FIPS 203), ML-DSA (FIPS 204) and SHA-3 (FIPS 202).
 *
 * cpu is the value returned by fastpq_cpu(), or another that the processor supports. The caller supplies random bytes.
 * There is no heap allocation and no global state.
 *
 * Arguments. Arrays have the declared sizes. A buffer that is written must not overlap another argument, and inputs must
 * not change during a call, since some are read more than once. A pointer that is passed with a length may be null if the
 * length is 0.
 *
 * Failure. Functions of type int return 1 on success and 0 otherwise. After a failure each byte of an output is unchanged
 * or zero, and a key that was to be prepared is all zero. fastpq_mldsa.h has the rule for ML-DSA key generation.
 *
 * Prepared (precomputed) keys and hash states must be aligned to 64 bytes, which malloc does not guarantee. As inputs they
 * must hold what the library wrote. They keep the target and flags they were made with, and their owner must clear them. A
 * prepared key may be copied and shared between threads. Only its tag is checked: for an all-zero key, or a key made by a
 * target that this build lacks, a call returns 0 and writes nothing.
 *
 * Stack. Allow 40 KiB for ML-KEM and 150 KiB for ML-DSA. The largest depths measured with gcc 13 and clang 18 are 33 KiB
 * and, for signing with an encoded key, 144 KiB. On ELF, link with -Wl,-z,now: lazy binding leaves registers on the stack.
 *
 * The floating-point exception flags are not preserved. */
#ifndef FASTPQ_H
#define FASTPQ_H
#include <stddef.h>
#include <stdint.h>
#ifdef __cplusplus
extern "C" {
#define FASTPQ_ALIGNED alignas(64)
#else
#define FASTPQ_ALIGNED _Alignas(64)
#endif

/* Returns a target and, on AArch64 (Linux, macOS), flags for PSTATE.DIT and the SB barrier. The call is slow, so cache the
 * result. To select another target, keep the flags: (fastpq_cpu() & ~255) | FASTPQ_PORTABLE. */
enum { FASTPQ_PORTABLE, FASTPQ_AVX2, FASTPQ_AVX512Y, FASTPQ_AVX512, FASTPQ_NEON, FASTPQ_SHA3, FASTPQ_APPLE, FASTPQ_ZEN, FASTPQ_V2, FASTPQ_DIT = 256, FASTPQ_SB = 512 };
unsigned fastpq_cpu(void);

/* SHA-3. absorb must not be called after squeeze. Full blocks of 136 or 168 bytes are absorbed by the assembly; other
 * input is XORed into the state by compiled C. */
typedef struct {
  FASTPQ_ALIGNED uint64_t state[25];
  unsigned cpu, rate, at, domain, squeezing;
} fastpq_sha3;
void fastpq_sha3_224_init(unsigned cpu, fastpq_sha3 *h);
void fastpq_sha3_256_init(unsigned cpu, fastpq_sha3 *h);
void fastpq_sha3_384_init(unsigned cpu, fastpq_sha3 *h);
void fastpq_sha3_512_init(unsigned cpu, fastpq_sha3 *h);
void fastpq_shake128_init(unsigned cpu, fastpq_sha3 *h);
void fastpq_shake256_init(unsigned cpu, fastpq_sha3 *h);
void fastpq_sha3_absorb(fastpq_sha3 *h, const uint8_t *in, size_t length);
void fastpq_sha3_squeeze(fastpq_sha3 *h, uint8_t *out, size_t length); /* for SHA3-n: n / 8 bytes */

/* ML-KEM-N, for N = 512, 768 and 1024.
 *
 * keygen           KeyGen_internal; seed is d followed by z.
 * encaps           Encaps_internal with the modulus check of section 7.2; m is random.
 * decaps           Decaps_internal with the hash check of section 7.3.
 * prepare_ek, _dk  the same checks, and the precomputation that depends only on the key.
 * keygen_prepared  ek and a prepared decapsulation key, from the seed. */
#define FASTPQ_MLKEM(N, K, EK, DK, CT)                                                                               \
  enum { FASTPQ_MLKEM##N##_EK = EK, FASTPQ_MLKEM##N##_DK = DK, FASTPQ_MLKEM##N##_CT = CT };                          \
  typedef struct { FASTPQ_ALIGNED uint8_t bytes[576 * K * (K + 1) + 64]; } fastpq_mlkem##N##_ek;                     \
  typedef struct { FASTPQ_ALIGNED uint8_t bytes[576 * K * (K + 1) + 1024 * K + 128]; } fastpq_mlkem##N##_dk;         \
  void fastpq_mlkem##N##_keygen(unsigned cpu, uint8_t ek[EK], uint8_t dk[DK], const uint8_t seed[64]);               \
  int fastpq_mlkem##N##_encaps(unsigned cpu, uint8_t ct[CT], uint8_t key[32], const uint8_t ek[EK], const uint8_t m[32]); \
  int fastpq_mlkem##N##_decaps(unsigned cpu, uint8_t key[32], const uint8_t ct[CT], const uint8_t dk[DK]);           \
  int fastpq_mlkem##N##_prepare_ek(unsigned cpu, fastpq_mlkem##N##_ek *p, const uint8_t ek[EK]);                     \
  int fastpq_mlkem##N##_prepare_dk(unsigned cpu, fastpq_mlkem##N##_dk *p, const uint8_t dk[DK]);                     \
  void fastpq_mlkem##N##_keygen_prepared(unsigned cpu, uint8_t ek[EK], fastpq_mlkem##N##_dk *p, const uint8_t seed[64]); \
  int fastpq_mlkem##N##_encaps_prepared(uint8_t ct[CT], uint8_t key[32], const fastpq_mlkem##N##_ek *p, const uint8_t m[32]); \
  int fastpq_mlkem##N##_decaps_prepared(uint8_t key[32], const uint8_t ct[CT], const fastpq_mlkem##N##_dk *p);
FASTPQ_MLKEM(512, 2, 800, 1632, 768)
FASTPQ_MLKEM(768, 3, 1184, 2400, 1088)
FASTPQ_MLKEM(1024, 4, 1568, 3168, 1568)

#include "fastpq_mldsa.h"

#ifdef __cplusplus
}
#endif
#endif
