/* Keccak-p[1600, 24] of FIPS 202, section 3. Word x + 5 y is the lane (x, y). */
#include <string.h>
#include "machine.h"

INLINE uint64_t rotate(uint64_t x, int n) { return x << n | x >> (-n & 63); }

INLINE uint64_t word_at(const uint8_t *p) {
  uint64_t w = 0;
#pragma GCC unroll 8
  for (int i = 0; i < 8; i++)
    w |= (uint64_t)p[i] << 8 * i;
  return w;
}

/* One round from a to b. Row y of the result is made of the lanes (x + 3 y, x). */
INLINE void round_(uint64_t b[25], const uint64_t a[25], uint64_t constant) {
  static const int8_t offset[25] = {0, 1, 62, 28, 27, 36, 44, 6, 55, 20, 3, 10, 43, 25, 39, 41, 45, 15, 21, 8, 18, 2, 61, 56, 14};
  uint64_t c[5], d[5], r[5];
#pragma GCC unroll 5
  for (int x = 0; x < 5; x++)
    c[x] = a[x] ^ a[x + 5] ^ a[x + 10] ^ a[x + 15] ^ a[x + 20];
#pragma GCC unroll 5
  for (int x = 0; x < 5; x++)
    d[x] = c[(x + 4) % 5] ^ rotate(c[(x + 1) % 5], 1);
#pragma GCC unroll 5
  for (int y = 0; y < 5; y++) {
#pragma GCC unroll 5
    for (int x = 0; x < 5; x++) {
      int from = (x + 3 * y) % 5;
      r[x] = rotate(a[from + 5 * x] ^ d[from], offset[from + 5 * x]);
    }
#pragma GCC unroll 5
    for (int x = 0; x < 5; x++)
      b[x + 5 * y] = r[x] ^ (~r[(x + 1) % 5] & r[(x + 2) % 5]);
  }
  b[0] ^= constant;
}

void fastpq_keccak_one_portable(uint64_t s[25]) {
  static const uint64_t constant[24] = {
      0x0000000000000001, 0x0000000000008082, 0x800000000000808a, 0x8000000080008000,
      0x000000000000808b, 0x0000000080000001, 0x8000000080008081, 0x8000000000008009,
      0x000000000000008a, 0x0000000000000088, 0x0000000080008009, 0x000000008000000a,
      0x000000008000808b, 0x800000000000008b, 0x8000000000008089, 0x8000000000008003,
      0x8000000000008002, 0x8000000000000080, 0x000000000000800a, 0x800000008000000a,
      0x8000000080008081, 0x8000000000008080, 0x0000000080000001, 0x8000000080008008,
  };
  uint64_t t[25];
  for (int i = 0; i < 24; i += 2) {
    round_(t, s, constant[i]);
    round_(s, t, constant[i + 1]);
  }
}

INLINE void absorb(uint64_t s[25], const uint8_t *in, size_t count, int words) {
  uint64_t a[25];
  memcpy(a, s, sizeof a);
  for (; count > 0; count--) {
    for (int i = 0; i < words; i++, in += 8)
      a[i] ^= word_at(in);
    fastpq_keccak_one_portable(a);
  }
  memcpy(s, a, sizeof a);
  memset(a, 0, sizeof a);
  __asm__ volatile("" : : "r"(a) : "memory");
  return;
}
void fastpq_keccak_one136_portable(uint64_t s[25], const uint8_t *in, size_t count) { absorb(s, in, count, 17); }
void fastpq_keccak_one168_portable(uint64_t s[25], const uint8_t *in, size_t count) { absorb(s, in, count, 21); }
