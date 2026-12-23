/* The ML-KEM routines in portable C, as specified in machine.h. */
#include <string.h>
#include "machine.h"
#define P(name) fastpq_kem_##name##_portable
enum { Q = 3329 };

/* A constant z with the nearest integer to 2^15 z / q. The product with a is a z - q round(a z / q), up to an error of
 * |a| / 2^16 before the rounding, so it is at most q (1/2 + |a| / 2^16). */
typedef struct { int16_t z, scaled; } known;
#define Z(z) {z, (z * 32768 + Q / 2) / Q}
INLINE int16_t times(int16_t a, known k) { return (int16_t)(a * k.z - Q * ((a * k.scaled + 16384) >> 15)); }

/* x mod q. reduce: at most q (1/2 + |x| / 209,000), since 10 is 2^15 / q + 0.157. canonical: in [0, q). narrow: below 0.79 q, for |x| < 2^26. */
INLINE int16_t reduce(int16_t x) { return times(x, (known)Z(1)); }
INLINE int16_t canonical(int16_t x) {
  int16_t r = reduce(x);
  return (int16_t)(r + (Q & (r >> opaque(15))));
}
INLINE int16_t narrow(int32_t x) { return (int16_t)(x - Q * ((((x + 512) >> 10) * 20159 + 32768) >> 16)); }

/* 17^BitRev7(i) mod q. */
static const known zeta[128] = {
    Z(1), Z(1729), Z(2580), Z(3289), Z(2642), Z(630), Z(1897), Z(848), Z(1062), Z(1919), Z(193), Z(797),
    Z(2786), Z(3260), Z(569), Z(1746), Z(296), Z(2447), Z(1339), Z(1476), Z(3046), Z(56), Z(2240), Z(1333),
    Z(1426), Z(2094), Z(535), Z(2882), Z(2393), Z(2879), Z(1974), Z(821), Z(289), Z(331), Z(3253), Z(1756),
    Z(1197), Z(2304), Z(2277), Z(2055), Z(650), Z(1977), Z(2513), Z(632), Z(2865), Z(33), Z(1320), Z(1915),
    Z(2319), Z(1435), Z(807), Z(452), Z(1438), Z(2868), Z(1534), Z(2402), Z(2647), Z(2617), Z(1481), Z(648),
    Z(2474), Z(3110), Z(1227), Z(910), Z(17), Z(2761), Z(583), Z(2649), Z(1637), Z(723), Z(2288), Z(1100),
    Z(1409), Z(2662), Z(3281), Z(233), Z(756), Z(2156), Z(3015), Z(3050), Z(1703), Z(1651), Z(2789), Z(1789),
    Z(1847), Z(952), Z(1461), Z(2687), Z(939), Z(2308), Z(2437), Z(2388), Z(733), Z(2337), Z(268), Z(641),
    Z(1584), Z(2298), Z(2037), Z(3220), Z(375), Z(2549), Z(2090), Z(1645), Z(1063), Z(319), Z(2773), Z(757),
    Z(2099), Z(561), Z(2466), Z(2594), Z(2804), Z(1092), Z(403), Z(1026), Z(1143), Z(2150), Z(2775), Z(886),
    Z(1722), Z(1212), Z(1874), Z(1029), Z(2110), Z(2935), Z(885), Z(2154),
};

/* 256 numbers of d bits; eight take d bytes. */
INLINE void encode(uint8_t *bytes, const int16_t *x, int d) {
  for (int i = 0; i < 256; i += 8) {
    uint32_t held = 0;
#pragma GCC unroll 8
    for (int j = 0, bits = 0; j < 8; j++) {
      held |= ((uint32_t)x[i + j] & ((1u << d) - 1)) << bits;
#pragma GCC unroll 2
      for (bits += d; bits >= 8; bits -= 8, held >>= 8)
        *bytes++ = (uint8_t)held;
    }
  }
}

INLINE void decode(int16_t *x, const uint8_t *bytes, int d) {
  for (int i = 0; i < 256; i += 8) {
    uint32_t held = 0;
#pragma GCC unroll 8
    for (int j = 0, bits = 0; j < 8; j++, bits -= d, held >>= d) {
#pragma GCC unroll 2
      for (; bits < d; bits += 8)
        held |= (uint32_t)*bytes++ << bits;
      x[i + j] = (int16_t)(held & ((1u << d) - 1));
    }
  }
}

/* round(2^d x / q) mod 2^d. Multiplication by ceil(2^35 / q) gives the exact quotient below 2^23. */
INLINE int16_t compress(int x, int d) {
  uint32_t n = ((uint32_t)canonical((int16_t)x) << d) + Q / 2;
  return (int16_t)(((uint64_t)n * 10321340 >> 35) & ((1u << d) - 1));
}

INLINE int16_t decompress(int16_t y, int d) { return (int16_t)((y * Q + (1 << (d - 1))) >> d); }

size_t P(sample)(kem_poly *a, const uint8_t *bytes, size_t blocks, size_t count) {
  for (size_t left = 56 * blocks; left > 0 && count < 256; left--, bytes += 3) {
    int16_t d1 = (int16_t)(bytes[0] | (bytes[1] & 15) << 8), d2 = (int16_t)(bytes[1] >> 4 | bytes[2] << 4);
    a->c[count] = d1;
    count += d1 < Q;
    a->c[count] = d2;
    count += d2 < Q;
  }
  return count < 256 ? count : 256;
}

/* Four coefficients take eta bytes. The bits are summed in adjacent fields of eta bits. */
INLINE void cbd(kem_poly *restrict f, const uint8_t *bytes, int eta) {
  const uint32_t lowest = eta == 2 ? 0x5555 : 0x249249, field = (1u << eta) - 1;
  for (int i = 0; i < 256; i += 4, bytes += eta) {
    uint32_t bits = bytes[0] | (uint32_t)bytes[1] << 8 | (eta == 3 ? (uint32_t)bytes[2] << 16 : 0), sums = 0;
    for (int j = 0; j < eta; j++)
      sums += bits >> j & lowest;
    for (int j = 0; j < 4; j++, sums >>= 2 * eta)
      f->c[i + j] = (int16_t)((int)(sums & field) - (int)(sums >> eta & field));
  }
}

/* For |x| < q. Each layer adds less than 0.8 q, so the words stay below 7 q. */
static void forward(int16_t *x) {
#pragma GCC unroll 7
  for (int len = 128, i = 1; len >= 2; len /= 2)
    for (int start = 0; start < 256; start += 2 * len, i++)
      for (int j = start; j < start + len; j++) {
        int16_t t = times(x[j + len], zeta[i]);
        x[j + len] = (int16_t)(x[j] - t);
        x[j] = (int16_t)(x[j] + t);
      }
  for (int i = 0; i < 256; i++)
    x[i] = reduce(x[i]);
}

/* For |x| < 0.79 q. Sums double in each layer: they are reduced to 2,000 after three layers and stay below 2^15 in the other four. */
static void inverse(int16_t *x) {
#pragma GCC unroll 7
  for (int len = 2, i = 127; len <= 128; len *= 2) {
    for (int start = 0; start < 256; start += 2 * len, i--)
      for (int j = start; j < start + len; j++) {
        int16_t t = x[j];
        x[j] = (int16_t)(t + x[j + len]);
        x[j + len] = times((int16_t)(x[j + len] - t), zeta[i]);
      }
    for (int j = 0; len == 8 && j < 256; j++)
      x[j] = reduce(x[j]);
  }
  for (int j = 0; j < 256; j++)
    x[j] = times(x[j], (known)Z(3303));
}

/* The factor is b, then b[2i + 1] times 17^(2 BitRev7(i) + 1), which is zeta[64 + i / 2] with the sign of (-1)^i. */
void P(prepare)(kem_factor *restrict b, const kem_poly *a) {
  for (int i = 0; i < 256; i++)
    b->c[i] = reduce(a->c[i]);
  for (int i = 0; i < 128; i += 2) {
    b->c[256 + i] = times(b->c[2 * i + 1], zeta[64 + i / 2]);
    b->c[257 + i] = (int16_t)-times(b->c[2 * i + 3], zeta[64 + i / 2]);
  }
}

/* The sum of a[i * stride] * b[i], below 8 * 4095 * 2000 before reduction. */
INLINE void row(int16_t *restrict w, const kem_poly *a, int stride, const kem_factor *b, int k) {
  for (int j = 0; j < 128; j++) {
    int32_t even = 0, odd = 0;
    for (int i = 0; i < k; i++) {
      const int16_t *x = a[i * stride].c + 2 * j, *y = b[i].c + 2 * j;
      even += x[0] * y[0] + x[1] * b[i].c[256 + j];
      odd += x[0] * y[1] + x[1] * y[0];
    }
    w[2 * j] = narrow(even);
    w[2 * j + 1] = narrow(odd);
  }
}

void P(pack12)(uint8_t bytes[384], const kem_poly *a) {
  int16_t x[256];
  for (int i = 0; i < 256; i++)
    x[i] = canonical(a->c[i]);
  encode(bytes, x, 12);
}

size_t P(unpack12)(kem_poly *a, const uint8_t bytes[384]) {
  unsigned above = 0;
  decode(a->c, bytes, 12);
  for (int i = 0; i < 256; i++)
    above |= (unsigned)(Q - 1 - a->c[i]) >> opaque(31);
  return above;
}

#define WITH_ETA(eta)                                                                        \
  void P(noise_ntt##eta)(kem_poly * a, const uint8_t *bytes, kem_poly *tmp) {                \
    (void)tmp, cbd(a, bytes, eta);                                                           \
    forward(a->c);                                                                           \
  }                                                                                          \
  void P(noise_prepare##eta)(kem_factor * b, const uint8_t *bytes, kem_poly *tmp) {          \
    P(noise_ntt##eta)(tmp, bytes, 0);                                                        \
    P(prepare)(b, tmp);                                                                      \
  }
WITH_ETA(2)
WITH_ETA(3)

#define WITH_D(d)                                                                            \
  void P(expand_prepare##d)(kem_factor * b, const uint8_t *bytes, kem_poly *tmp) {           \
    decode(tmp->c, bytes, d);                                                                \
    for (int i = 0; i < 256; i++)                                                            \
      tmp->c[i] = decompress(tmp->c[i], d);                                                  \
    forward(tmp->c);                                                                         \
    P(prepare)(b, tmp);                                                                      \
  }
WITH_D(10)
WITH_D(11)

/* m is added unless it is null. */
INLINE void encrypt(uint8_t *bytes, const kem_poly *a, const kem_factor *b, const uint8_t *noise, const uint8_t *m, kem_poly *tmp,
                    int k, int d) {
  int16_t *w = tmp[0].c, *e = tmp[1].c;
  row(w, a, 1, b, k);
  inverse(w);
  cbd(tmp + 1, noise, 2);
  for (int i = 0; i < 256; i++)
    w[i] = compress(w[i] + e[i] + (m ? -(m[i / 8] >> i % 8 & opaque(1)) & (Q + 1) / 2 : 0), d);
  encode(bytes, w, d);
}

INLINE uint64_t word(const uint8_t *p) {
  uint64_t w;
  memcpy(&w, p, 8);
  return w;
}

#define WITH_K(k, du, dv)                                                                                            \
  void P(key_row##k)(uint8_t bytes[384], const kem_poly *a, const kem_factor *b, const kem_poly *e) {                \
    int16_t x[256];                                                                                                  \
    row(x, a, k, b, k);                                                                                              \
    for (int i = 0; i < 256; i++)                                                                                    \
      x[i] = canonical((int16_t)(x[i] + e->c[i]));                                                                   \
    encode(bytes, x, 12);                                                                                            \
  }                                                                                                                  \
  void P(encrypt_u##k)(uint8_t * bytes, const kem_poly *a, const kem_factor *b, const uint8_t noise[128], kem_poly *tmp) { \
    encrypt(bytes, a, b, noise, 0, tmp, k, du);                                                                      \
  }                                                                                                                  \
  void P(encrypt_v##k)(uint8_t * bytes, const kem_poly *a, const kem_factor *b, const uint8_t noise[128],            \
                       const uint8_t m[32], kem_poly *tmp) {                                                         \
    encrypt(bytes, a, b, noise, m, tmp, k, dv);                                                                      \
  }                                                                                                                  \
  void P(decrypt##k)(uint8_t m[32], const kem_poly *a, const kem_factor *b, const uint8_t *v, kem_poly *tmp) {       \
    int16_t *w = tmp[0].c, *x = tmp[1].c;                                                                            \
    row(w, a, 1, b, k);                                                                                              \
    inverse(w);                                                                                                      \
    decode(x, v, dv);                                                                                                \
    for (int i = 0; i < 256; i++)                                                                                    \
      x[i] = compress(decompress(x[i], dv) - w[i], 1);                                                               \
    encode(m, x, 1);                                                                                                 \
  }                                                                                                                  \
  void P(select##k)(uint8_t out[32], const uint8_t key[32], const uint8_t other[32], const uint8_t *c,               \
                    const uint8_t *c2) {                                                                             \
    uint64_t differ = 0;                                                                                             \
    for (int i = 0; i < 32 * (du * k + dv); i += 8)                                                                  \
      differ |= word(c + i) ^ word(c2 + i);                                                                          \
    differ = -(-(uint64_t)(uint32_t)(differ | differ >> 32) >> opaque(63));                                          \
    __asm__("" : "+r"(differ));                                                                                      \
    for (int i = 0; i < 32; i += 8) {                                                                                \
      uint64_t w = (word(key + i) & ~differ) | (word(other + i) & differ);                                           \
      memcpy(out + i, &w, 8);                                                                                        \
    }                                                                                                                \
  }
WITH_K(2, 10, 4)
WITH_K(3, 10, 4)
WITH_K(4, 11, 5)
