/* The samplers of machine_dsa.h in portable C. */
#include <string.h>
#include "machine_dsa.h"

#define F(name) fastpq_dsa_##name##_portable
enum { Q = DSA_Q };

size_t F(sample)(int32_t *a, const uint8_t *bytes, size_t blocks, size_t count) {
  for (size_t left = 56 * blocks; left > 0 && count < 256; left--, bytes += 3) {
    a[count] = bytes[0] | bytes[1] << 8 | (bytes[2] & 127) << 16;
    count += a[count] < Q;
  }
  return count;
}

/* b mod 5 is b - 5 floor(13 b / 64) for b < 16. */
static size_t eta(int8_t *s, const uint8_t *bytes, size_t count, int eta) {
  for (unsigned i = 0; i < 272 && count < 256; i++) {
    int b = bytes[i / 2] >> (i % 2 * 4) & 15;
    s[count] = (int8_t)(eta == 2 ? 2 - b + 5 * (13 * b >> 6) : 4 - b);
    count += b < (eta == 2 ? 15 : 9);
  }
  return count;
}
size_t F(eta2)(int8_t *s, const uint8_t *bytes, size_t count) { return eta(s, bytes, count, 2); }
size_t F(eta4)(int8_t *s, const uint8_t *bytes, size_t count) { return eta(s, bytes, count, 4); }

/* First collects the accepted bytes, then shuffles: term[p] is the index of the term at position p, or 63 if there is none. */
size_t F(challenge)(uint16_t *offsets, const uint8_t *bytes, size_t len, size_t tau) {
  uint8_t taken[64] = {0}, term[256], place[64] = {0};
  uint64_t signs = 0;
  size_t n = 0, first = 256 - tau;
  memset(offsets, 0, 128);
  for (size_t b = 8; b < len && n < tau; b++) {
    taken[n] = bytes[b];
    n += bytes[b] <= first + n;
  }
  if (n < tau) return 0;
  memset(term, 63, sizeof term);
  for (n = 0; n < tau; n++) {
    uint8_t j = taken[n], moved = term[j];
    place[moved] = (uint8_t)(first + n);
    term[first + n] = moved;
    term[j] = (uint8_t)n;
    place[n] = j;
  }
  for (unsigned b = 0; b < 8; b++) signs |= (uint64_t)bytes[b] << 8 * b;
  for (n = 0; n < tau; n++, signs >>= 1) offsets[n] = (uint16_t)(256 + 256 * (signs & 1) - place[n]);
  return 1;
}
