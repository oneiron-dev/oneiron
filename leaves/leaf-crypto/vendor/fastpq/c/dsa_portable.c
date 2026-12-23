/* The routines of machine_dsa.h in portable C. hat is the NTT in the order of FIPS 204, and low is the low part itself. Byte t
 * of a window holds entries t and t + 128 of -s, s, -s, plus eta, in its two halves. A tail holds -t0, t0, -t0 in 16 bits, the
 * addresses of the terms of c, the NTT of -2^13 t1, or the NTT of c and the address of t1. */
#include <string.h>
#include "machine.h"
#include "machine_dsa.h"
#include "dsa_tables.h"

#define F(name) fastpq_dsa_##name##_portable
typedef struct { int16_t c[768]; } halves;
typedef struct { dsa_hat c; const uint8_t *t; } ready;
enum { Q = DSA_Q, GAMMA88 = (Q - 1) / 88, GAMMA32 = (Q - 1) / 32 };

/* All ones if x < 0. */
static int32_t negative(int32_t x) { return x >> opaque(31); }

/* x mod q in [0, q), for |x| < q. */
static int32_t canonical(int32_t x) { return x + (Q & negative(x)); }

/* 1 if |x| >= bound, else 0. */
static uint32_t beyond(int32_t x, int32_t bound) {
  return (uint32_t)(((uint64_t)(2 * bound - 2) - (uint32_t)(x + bound - 1)) >> opaque(63));
}

/* x w mod q by Shoup multiplication. The quotient is off by at most 1/4 + 1/2, so the result is within 3q/4. */
static int32_t times(int32_t x, const int32_t w[2]) {
  int64_t quotient = ((int64_t)x * w[1] + ((int64_t)1 << 31)) >> 32;
  return (int32_t)((int64_t)x * w[0] - quotient * Q);
}

/* x / 2^32 mod q, within q/2 + |x| / 2^32. 58728449 is 1/q modulo 2^32. */
static int32_t montgomery(int64_t x) {
  int32_t m = (int32_t)((uint32_t)x * 58728449u);
  return (int32_t)((x - (int64_t)m * Q) >> 32);
}

/* Each of eight layers adds 3q/4, so entries below q end below 7q. */
static void ntt(int32_t *f) {
  for (unsigned len = 128, k = 1; len; len /= 2)
    for (unsigned start = 0; start < 256; start += 2 * len, k++)
      for (unsigned j = start; j < start + len; j++) {
        int32_t t = times(f[j + len], roots[k]);
        f[j + len] = f[j] - t;
        f[j] += t;
      }
}

/* w = NTT^-1 of the sum of a[i] b[i], within 3q/4; c t is added if c is not null. The sum is below 98q^2 < 2^53, so the inverse starts
 * within 0.7q, and eight doublings stay below 2^31 = 256.2q. The last multiplication cancels the factor 2^-32. */
static void row(int32_t *w, const dsa_poly *a, const dsa_hat *b, unsigned n, const dsa_hat *c, const dsa_hat *t) {
  for (unsigned j = 0; j < 256; j++) {
    int64_t sum = c ? (int64_t)c->c[j] * t->c[j] : 0;
    for (unsigned i = 0; i < n; i++) sum += (int64_t)a[i].c[j] * b[i].c[j];
    w[j] = montgomery(sum);
  }
  for (unsigned len = 1, k = 255; len < 256; len *= 2)
    for (unsigned start = 0; start < 256; start += 2 * len, k--)
      for (unsigned j = start; j < start + len; j++) {
        int32_t t = w[j + len] - w[j];
        w[j] += w[j + len];
        w[j + len] = times(t, roots[k]);
      }
  for (unsigned j = 0; j < 256; j++) w[j] = times(w[j], roots[0]);
}

/* Packs 256 numbers of the given width in bits into bytes, and back. */
static void pack(uint8_t *out, const int32_t *x, unsigned bits) {
  uint64_t held = 0;
  for (unsigned j = 0, n = 0; j < 256; j++)
    for (held |= (uint64_t)((uint32_t)x[j] & ((1u << bits) - 1)) << n, n += bits; n >= 8; n -= 8, held >>= 8) *out++ = (uint8_t)held;
}

static void unpack(int32_t *x, const uint8_t *in, unsigned bits) {
  uint64_t held = 0;
  for (unsigned j = 0, n = 0; j < 256; j++, n -= bits, held >>= bits) {
    for (; n < bits; n += 8) held |= (uint64_t)*in++ << n;
    x[j] = (int32_t)(held & ((1u << bits) - 1));
  }
}

/* Decompose for r in [0, q): returns r1. It is the floor of (r + gamma - 1) / (2 gamma), except that the top value maps to 0.
 * Multiplication by ceil(2^48 / (2 gamma)) gives the exact quotient below 2^24. */
static int32_t decompose(int32_t *r0, int32_t r, int32_t gamma) {
  uint64_t inverse = ((uint64_t)1 << 48) / (uint64_t)(2 * gamma) + 1;
  int32_t r1 = (int32_t)((uint64_t)(r + gamma - 1) * inverse >> 48);
  int32_t top = negative((Q - 1) / (2 * gamma) - 1 - r1);
  *r0 = r - r1 * 2 * gamma + top;
  return r1 & ~top;
}

/* Key generation */

static void pack_eta(uint8_t *out, const int8_t *s, int eta) {
  int32_t x[256];
  for (unsigned j = 0; j < 256; j++) x[j] = eta - s[j];
  pack(out, x, eta == 2 ? 3 : 4);
}
void F(pack_eta2)(uint8_t *out, const int8_t *s) { pack_eta(out, s, 2); }
void F(pack_eta4)(uint8_t *out, const int8_t *s) { pack_eta(out, s, 4); }

void F(ntt_small)(dsa_hat *out, const int8_t *s, void *scratch) {
  (void)scratch;
  for (unsigned j = 0; j < 256; j++) out->c[j] = s[j];
  ntt(out->c);
}

static void key_row(uint8_t *t1, uint8_t *t0, const dsa_poly *a, const dsa_hat *s, const int8_t *s2, int32_t *t, unsigned l) {
  int32_t *high = t + 256;
  row(t, a, s, l, 0, 0);
  for (unsigned j = 0; j < 256; j++) {
    int32_t r = canonical(t[j] + s2[j]);
    high[j] = (r + 4095) >> 13;
    t[j] = 4096 - (r - (high[j] << 13));
  }
  pack(t1, high, 10);
  pack(t0, t, 13);
}

/* Signing */

static unsigned windows(dsa_window *out, const uint8_t *packed, int32_t *x, int eta) {
  uint32_t bad = 0;
  unpack(x, packed, eta == 2 ? 3 : 4);
  for (unsigned j = 0; j < 256; j++) {
    bad |= (uint32_t)(2 * eta - x[j]) >> opaque(31);
    x[256 + j] = 2 * eta - x[j];
    x[512 + j] = x[j];
  }
  for (unsigned t = 0; t < 640; t++) out->b[t] = (uint8_t)(x[t] + 16 * x[t + 128]);
  return bad;
}
size_t F(windows2)(dsa_window *out, const uint8_t *packed, void *scratch) { return windows(out, packed, scratch, 2); }
size_t F(windows4)(dsa_window *out, const uint8_t *packed, void *scratch) { return windows(out, packed, scratch, 4); }

/* Copies the terms of a product with c into contiguous memory. */
static void gather(uint8_t *terms, const dsa_aimed *c, size_t further, size_t bytes, size_t tau) {
  for (size_t n = 0; n < tau; n++) memcpy(terms + bytes * n, c->at[n] + further, bytes);
}

/* c s + beta, from 0 to 2 beta <= 392. */
static void small_product(int32_t *sum, const uint8_t *terms, unsigned tau) {
  memset(sum, 0, 1024);
  for (unsigned n = 0; n < tau; n++)
    for (unsigned j = 0; j < 128; j++) {
      sum[j] += terms[128 * n + j] & 15;
      sum[128 + j] += terms[128 * n + j] >> 4;
    }
}

static unsigned unpack_ntt(dsa_hat *out, const uint8_t *packed, unsigned log_gamma1, int32_t beta) {
  uint32_t bad = 0;
  unpack(out->c, packed, log_gamma1 + 1);
  for (unsigned j = 0; j < 256; j++) {
    out->c[j] = (1 << log_gamma1) - out->c[j];
    bad |= beyond(out->c[j], (1 << log_gamma1) - beta);
  }
  ntt(out->c);
  return bad;
}
void F(mask_ntt17)(dsa_hat *out, const uint8_t *mask, void *scratch) { (void)scratch, unpack_ntt(out, mask, 17, 0); }
void F(mask_ntt19)(dsa_hat *out, const uint8_t *mask, void *scratch) { (void)scratch, unpack_ntt(out, mask, 19, 0); }

static void commit_row(uint8_t *w1, dsa_low *low, const dsa_poly *a, const dsa_hat *y, int32_t *high, unsigned l, int32_t gamma) {
  row(low->c, a, y, l, 0, 0);
  for (unsigned j = 0; j < 256; j++) high[j] = decompose(&low->c[j], canonical(low->c[j]), gamma);
  pack(w1, high, gamma == GAMMA88 ? 6 : 4);
}

static size_t r0(dsa_low *low, const uint8_t *terms, int32_t *cs, unsigned tau, int32_t beta, int32_t bound) {
  uint32_t bad = 0;
  small_product(cs, terms, tau);
  for (unsigned j = 0; j < 256; j++) {
    low->c[j] -= cs[j] - beta;
    bad |= beyond(low->c[j], bound);
  }
  return bad;
}

/* The mask is packed as gamma1 - y, so z is packed as that number minus c s1. */
static size_t z(uint8_t *out, const uint8_t *mask, const uint8_t *terms, int32_t *x, unsigned tau, unsigned log_gamma1, int32_t beta) {
  int32_t *cs = x + 256;
  uint32_t bad = 0;
  small_product(cs, terms, tau);
  unpack(x, mask, log_gamma1 + 1);
  for (unsigned j = 0; j < 256; j++) {
    x[j] -= cs[j] - beta;
    bad |= beyond(x[j] - (1 << log_gamma1), (1 << log_gamma1) - beta);
  }
  pack(out, x, log_gamma1 + 1);
  return bad;
}

void F(prepare_t0)(dsa_tail *out, const uint8_t *packed, void *scratch) {
  int32_t *x = scratch;
  int16_t *window = ((halves *)out)->c;
  unpack(x, packed, 13);
  for (unsigned j = 0; j < 256; j++) {
    window[256 + j] = (int16_t)(4096 - x[j]);
    window[j] = (int16_t)(x[j] - 4096);
    window[512 + j] = window[j];
  }
}

static size_t hint(uint8_t *bits, const dsa_low *low, const uint8_t *w1, const uint8_t *terms, int32_t *ct, unsigned tau, int32_t gamma) {
  int32_t *high = ct + 256, ones = 0;
  int16_t t;
  uint32_t bad = 0;
  memset(ct, 0, 1024);
  for (unsigned n = 0; n < tau; n++)
    for (unsigned j = 0; j < 256; j++, terms += 2) {
      memcpy(&t, terms, 2);
      ct[j] += t;
    }
  unpack(high, w1, gamma == GAMMA88 ? 6 : 4);
  for (unsigned j = 0; j < 256; j++) {
    int32_t x = low->c[j] + ct[j];
    bad |= beyond(ct[j], gamma);
    high[j] = (uint32_t)((gamma - x) | (x + gamma + negative(-high[j]))) >> opaque(31);
    ones += high[j];
  }
  pack(bits, high, 1);
  return (unsigned)ones + 1024 * bad;
}

/* Verification */

void F(prepare_t1)(dsa_tail *out, const uint8_t *packed, void *scratch) {
  (void)scratch;
  int32_t *x = ((dsa_hat *)out)->c;
  unpack(x, packed, 10);
  for (unsigned j = 0; j < 256; j++) x[j] *= -8192;
  ntt(x);
}

static __attribute__((noinline)) void verify_c(dsa_hat *out, void *scratch, const int8_t *terms) {
  (void)scratch;
  for (unsigned j = 0; j < 256; j++) out->c[j] = terms[j];
  ntt(out->c);
}

/* UseHint from the index a of the half interval: w1 is a / 2 without a hint, and with one it is one more for odd a and one less for even a. */
static void verify_row(uint8_t *w1, const dsa_poly *a, const dsa_hat *z, const dsa_hat *c, const dsa_hat *t, int32_t *w,
                       unsigned l, int32_t gamma) {
  int32_t *h = w + 256, m = (Q - 1) / (2 * gamma);
  uint64_t inverse = ((uint64_t)1 << 48) / (uint64_t)gamma + 1;
  row(w, a, z, l, c, t);
  unpack(h, w1, 1);
  for (unsigned j = 0; j < 256; j++) {
    int32_t half = (int32_t)((uint64_t)(canonical(w[j]) + gamma - 1) * inverse >> 48);
    half &= negative(half - 2 * m);
    int32_t high = half >> 1, moved = 2 * half - 3 * high - 1;
    moved += m & negative(moved);
    moved &= negative(moved - m);
    w[j] = high ^ (-h[j] & (high ^ moved));
  }
  pack(w1, w, gamma == GAMMA88 ? 6 : 4);
}

/* These routines work on a copy of the terms, which is cleared afterwards. */
#define WITH_TERMS(name, params, call) static __attribute__((noinline)) size_t F(name##_terms) params { return call; }
#define GATHERED(c, bytes, tau, call) \
  uint8_t terms[bytes * tau]; \
  gather(terms, c, further, bytes, tau); \
  size_t result = call; \
  memset(terms, 0, sizeof terms); \
  __asm__ volatile("" : : "r"(terms) : "memory"); \
  return result;

#define SET(N, L, TAU, BETA, LOG_GAMMA1, GAMMA2) \
  void F(key_row##N)(uint8_t *t1, uint8_t *t0, const dsa_poly *a, const dsa_hat *s, const int8_t *s2, void *scratch) { \
    key_row(t1, t0, a, s, s2, scratch, L); \
  } \
  void F(commit_row##N)(uint8_t *w1, dsa_low *low, const dsa_poly *a, const dsa_hat *y, void *scratch) { \
    commit_row(w1, low, a, y, scratch, L, GAMMA2); \
  } \
  WITH_TERMS(r0_##N, (dsa_low *low, const uint8_t *terms, void *scratch), r0(low, terms, scratch, TAU, BETA, GAMMA2 - BETA)) \
  size_t F(r0_##N)(dsa_low *low, const dsa_aimed *c, size_t further, void *scratch) { \
    GATHERED(c, 128, TAU, F(r0_##N##_terms)(low, terms, scratch)) \
  } \
  WITH_TERMS(z_##N, (uint8_t *out, const uint8_t *mask, const uint8_t *terms, void *scratch), \
             z(out, mask, terms, scratch, TAU, LOG_GAMMA1, BETA)) \
  size_t F(z_##N)(uint8_t *out, const uint8_t *mask, const dsa_aimed *c, size_t further, void *scratch) { \
    GATHERED(c, 128, TAU, F(z_##N##_terms)(out, mask, terms, scratch)) \
  } \
  void F(aim##N)(dsa_aimed *out, const uint16_t *offsets, const dsa_window *s) { \
    for (size_t n = 0; n < TAU; n++) out->at[n] = (const uint8_t *)s + offsets[n]; \
  } \
  void F(hint_c##N)(dsa_tail *out, const uint16_t *offsets, const dsa_tail *t, void *scratch) { \
    (void)scratch; \
    for (size_t n = 0; n < TAU; n++) ((dsa_aimed *)out)->at[n] = (const uint8_t *)((const uint16_t *)t + offsets[n]); \
  } \
  void F(verify_c##N)(dsa_tail *out, const uint16_t *offsets, const dsa_tail *t, void *scratch, const int8_t *terms) { \
    (void)offsets; \
    verify_c(&((ready *)out)->c, scratch, terms); \
    ((ready *)out)->t = (const uint8_t *)t; \
  } \
  WITH_TERMS(hint##N, (uint8_t *bits, const dsa_low *low, const uint8_t *w1, const uint8_t *terms, void *scratch), \
             hint(bits, low, w1, terms, scratch, TAU, GAMMA2)) \
  size_t F(hint##N)(uint8_t *bits, const dsa_low *low, const uint8_t *w1, size_t further, const dsa_tail *c, void *scratch) { \
    GATHERED((const dsa_aimed *)c, 512, TAU, F(hint##N##_terms)(bits, low, w1, terms, scratch)) \
  } \
  size_t F(z_ntt##N)(dsa_hat *out, const uint8_t *packed, void *scratch) { \
    return (void)scratch, unpack_ntt(out, packed, LOG_GAMMA1, BETA); \
  } \
  static __attribute__((noinline)) void F(verify_row##N##_terms)(uint8_t *w1, const dsa_poly *a, const dsa_hat *z, const dsa_hat *c, \
                                                               const dsa_hat *t, void *scratch) { \
    verify_row(w1, a, z, c, t, scratch, L, GAMMA2); \
  } \
  void F(verify_row##N)(uint8_t *w1, const dsa_poly *a, const dsa_hat *z, size_t further, const dsa_tail *c, void *scratch) { \
    dsa_hat t; \
    memcpy(&t, ((const ready *)c)->t + further, sizeof t); \
    F(verify_row##N##_terms)(w1, a, z, &((const ready *)c)->c, &t, scratch); \
  }
SET(44, 4, 39, 78, 17, GAMMA88)
SET(65, 5, 49, 196, 19, GAMMA32)
SET(87, 7, 60, 120, 19, GAMMA32)
