/* The functions of each target, as X(stack, type, name, (parameters), (arguments), where, p). The public function
 * fastpq_name calls T(name) of the target selected by cpu.
 * stack   KiB of stack that the portable target may use, cleared after the call.
 * type    int or void; always means void in the targets and int in the public function, which rejects an empty key.
 * where   FROM takes cpu as first parameter, INTO also stores the tag in the prepared key p, IN reads cpu from p, AT from the field p. */
#ifndef FASTPQ_API_H
#define FASTPQ_API_H
#include "edge.h"
#include "fastpq.h"

typedef uint8_t *out;
typedef const uint8_t *in;

/* The pointer to an empty string may be null, so the targets get another valid pointer in its place. */
#define OR(p, length, other) (length ? p : other)

#define SHA3_FUNCTIONS(X) \
  X(2, void, sha3_absorb, (fastpq_sha3 *h, in m, size_t n), (h, OR(m, n, (in)h), n), AT, h->cpu) \
  X(2, void, sha3_squeeze, (fastpq_sha3 *h, out m, size_t n), (h, OR(m, n, (out)h), n), AT, h->cpu)

#define MLKEM_FUNCTIONS(X, N) \
  X(N / 32, void, mlkem##N##_keygen, (out ek, out dk, in seed), (ek, dk, seed), FROM, 0) \
  X(N / 32, int, mlkem##N##_encaps, (out ct, out key, in ek, in m), (ct, key, ek, m), FROM, 0) \
  X(N / 32, int, mlkem##N##_decaps, (out key, in ct, in dk), (key, ct, dk), FROM, 0) \
  X(6, int, mlkem##N##_prepare_ek, (fastpq_mlkem##N##_ek *p, in ek), (p, ek), INTO, p) \
  X(6, int, mlkem##N##_prepare_dk, (fastpq_mlkem##N##_dk *p, in dk), (p, dk), INTO, p) \
  X(N / 64 + 4, void, mlkem##N##_keygen_prepared, (out ek, fastpq_mlkem##N##_dk *p, in seed), (ek, p, seed), INTO, p) \
  X(N / 64 + 4, always, mlkem##N##_encaps_prepared, (out ct, out key, const fastpq_mlkem##N##_ek *p, in m), (ct, key, p, m), IN, p) \
  X(N / 64 + 4, always, mlkem##N##_decaps_prepared, (out key, in ct, const fastpq_mlkem##N##_dk *p), (key, ct, p), IN, p)

#define MLDSA_FUNCTIONS(X, N, SIGN) \
  X(N / 3 + 14, int, mldsa##N##_keygen, (out pk, out sk, in seed), (pk, sk, seed), FROM, 0) \
  X(SIGN, int, mldsa##N##_sign, (out sig, in sk, in m, size_t n, in c, size_t cn, in rnd), (sig, sk, OR(m, n, rnd), n, OR(c, cn, rnd), cn, rnd), FROM, 0) \
  X(SIGN, int, mldsa##N##_sign_mu, (out sig, in sk, in mu, in rnd), (sig, sk, mu, rnd), FROM, 0) \
  X(N / 3 + 17, int, mldsa##N##_verify, (in pk, in sig, in m, size_t n, in c, size_t cn), (pk, sig, OR(m, n, sig), n, OR(c, cn, sig), cn), FROM, 0) \
  X(N / 3 + 17, int, mldsa##N##_verify_mu, (in pk, in sig, in mu), (pk, sig, mu), FROM, 0) \
  X(8, int, mldsa##N##_prepare_sk, (fastpq_mldsa##N##_signer *p, in sk), (p, sk), INTO, p) \
  X(29, int, mldsa##N##_keygen_prepared, (out pk, fastpq_mldsa##N##_signer *p, in seed), (pk, p, seed), INTO, p) \
  X(N / 2 + 27, int, mldsa##N##_sign_prepared, (out sig, const fastpq_mldsa##N##_signer *p, in m, size_t n, in c, size_t cn, in rnd), (sig, p, OR(m, n, rnd), n, OR(c, cn, rnd), cn, rnd), IN, p) \
  X(N / 2 + 27, int, mldsa##N##_sign_prepared_mu, (out sig, const fastpq_mldsa##N##_signer *p, in mu, in rnd), (sig, p, mu, rnd), IN, p) \
  X(10, int, mldsa##N##_prepare_pk, (fastpq_mldsa##N##_verifier *p, in pk), (p, pk), INTO, p) \
  X(23, int, mldsa##N##_verify_prepared, (const fastpq_mldsa##N##_verifier *p, in sig, in m, size_t n, in c, size_t cn), (p, sig, OR(m, n, sig), n, OR(c, cn, sig), cn), IN, p) \
  X(23, int, mldsa##N##_verify_prepared_mu, (const fastpq_mldsa##N##_verifier *p, in sig, in mu), (p, sig, mu), IN, p)

#define MLKEM_ALL(X) SHA3_FUNCTIONS(X) MLKEM_FUNCTIONS(X, 512) MLKEM_FUNCTIONS(X, 768) MLKEM_FUNCTIONS(X, 1024)
#define MLDSA_ALL(X)                                                                                                     \
  X(3, int, mldsa_mu, (out mu, in tr, int domain, in c, size_t cn, in m, size_t n), (mu, tr, domain, OR(c, cn, tr), cn, OR(m, n, tr), n), FROM, 0) \
  MLDSA_FUNCTIONS(X, 44, 74) MLDSA_FUNCTIONS(X, 65, 100) MLDSA_FUNCTIONS(X, 87, 142)
#define FUNCTIONS(X) MLKEM_ALL(X) MLDSA_ALL(X)

#define INNER_int int
#define INNER_void void
#define INNER_always void
#define DECLARE(stack, type, name, parameters, ...) INNER_##type T(name) parameters;
#endif
