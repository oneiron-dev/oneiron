/* ML-DSA (FIPS 204), included by fastpq.h. N is 44, 65 or 87. Keys and signatures have the standard encodings.
 *
 * rnd is 32 random bytes, or zeros for deterministic signatures. The _mu functions take the message representative, which
 * fastpq_mldsa_mu computes: tr is bytes 64 to 127 of the private key, or SHAKE256(pk, 64), and domain is 0, or 1 for
 * HashML-DSA with OID || PH(M) as the message.
 *
 * A call returns 0 if the signature is invalid, the context is longer than 255 bytes, s1 or s2 in the private key is out of
 * range, or domain is neither 0 nor 1. It may also return 0 if a sampler reaches its bound or signing has made 1024
 * attempts. These bounds exceed those of FIPS 204, appendix C; for a generated key a call reaches one with an estimated
 * probability of about 2^-320 or less. After a failed key generation sk, or the prepared key, is zero and pk is not to be used.
 *
 * Parts of the message, the context, mu and the signature may remain on the stack, and verification does not run in
 * constant time. If they are confidential (FIPS 204, section 3.6.3), the caller must clear its stack. The time of signing
 * depends on the commitment hash and the outcome of each attempt.
 *
 * A prepared key holds the expanded matrix and contains no pointers. */
#ifndef FASTPQ_H
#include "fastpq.h"
#elif !defined(FASTPQ_MLDSA_H)
#define FASTPQ_MLDSA_H

int fastpq_mldsa_mu(unsigned cpu, uint8_t mu[64], const uint8_t tr[64], int domain, const uint8_t *context, size_t context_len,
                    const uint8_t *message, size_t len);

#define FASTPQ_MLDSA(N, K, L, PK, SK, SIG)                                                                                 \
  enum { FASTPQ_MLDSA##N##_PK = PK, FASTPQ_MLDSA##N##_SK = SK, FASTPQ_MLDSA##N##_SIG = SIG };                              \
  typedef struct { FASTPQ_ALIGNED uint8_t opaque[128 + 1024 * K * L + 832 * (K + L) + 1664 * K]; } fastpq_mldsa##N##_signer; \
  typedef struct { FASTPQ_ALIGNED uint8_t opaque[128 + 1024 * K * L + 1664 * K]; } fastpq_mldsa##N##_verifier;               \
  int fastpq_mldsa##N##_keygen(unsigned cpu, uint8_t pk[PK], uint8_t sk[SK], const uint8_t seed[32]);                      \
  int fastpq_mldsa##N##_sign(unsigned cpu, uint8_t sig[SIG], const uint8_t sk[SK], const uint8_t *message, size_t len,     \
                             const uint8_t *context, size_t context_len, const uint8_t rnd[32]);                           \
  int fastpq_mldsa##N##_sign_mu(unsigned cpu, uint8_t sig[SIG], const uint8_t sk[SK], const uint8_t mu[64],                \
                                const uint8_t rnd[32]);                                                                    \
  int fastpq_mldsa##N##_verify(unsigned cpu, const uint8_t pk[PK], const uint8_t sig[SIG], const uint8_t *message,         \
                               size_t len, const uint8_t *context, size_t context_len);                                    \
  int fastpq_mldsa##N##_verify_mu(unsigned cpu, const uint8_t pk[PK], const uint8_t sig[SIG], const uint8_t mu[64]);       \
  int fastpq_mldsa##N##_prepare_sk(unsigned cpu, fastpq_mldsa##N##_signer *key, const uint8_t sk[SK]);                     \
  int fastpq_mldsa##N##_keygen_prepared(unsigned cpu, uint8_t pk[PK], fastpq_mldsa##N##_signer *key,                       \
                                        const uint8_t seed[32]);                                                           \
  int fastpq_mldsa##N##_sign_prepared(uint8_t sig[SIG], const fastpq_mldsa##N##_signer *key, const uint8_t *message,       \
                                      size_t len, const uint8_t *context, size_t context_len, const uint8_t rnd[32]);      \
  int fastpq_mldsa##N##_sign_prepared_mu(uint8_t sig[SIG], const fastpq_mldsa##N##_signer *key, const uint8_t mu[64],      \
                                         const uint8_t rnd[32]);                                                           \
  int fastpq_mldsa##N##_prepare_pk(unsigned cpu, fastpq_mldsa##N##_verifier *key, const uint8_t pk[PK]);                   \
  int fastpq_mldsa##N##_verify_prepared(const fastpq_mldsa##N##_verifier *key, const uint8_t sig[SIG],                     \
                                        const uint8_t *message, size_t len, const uint8_t *context, size_t context_len);   \
  int fastpq_mldsa##N##_verify_prepared_mu(const fastpq_mldsa##N##_verifier *key, const uint8_t sig[SIG],                  \
                                           const uint8_t mu[64]);

FASTPQ_MLDSA(44, 4, 4, 1312, 2560, 2420)
FASTPQ_MLDSA(65, 6, 5, 1952, 4032, 3309)
FASTPQ_MLDSA(87, 8, 7, 2592, 4896, 4627)
#endif
