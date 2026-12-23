/* The sponge of FIPS 202 on byte strings. at is the number of bytes of the current block already used. */

INLINE void add_bytes(uint64_t *s, size_t at, const uint8_t *in, size_t n) {
  for (; n > 0 && at % 8; n--, at++)
    s[at / 8] ^= (uint64_t)*in++ << at % 8 * 8;
  for (; n >= 8; n -= 8, at += 8, in += 8)
    s[at / 8] ^= word_from(in);
  for (; n > 0; n--, at++)
    s[at / 8] ^= (uint64_t)*in++ << at % 8 * 8;
}

INLINE size_t absorb_at(uint64_t *s, size_t rate, size_t at, const uint8_t *in, size_t length) {
  while (length > 0) {
    size_t n = rate - at;
    if (at == 0 && length >= n && (n == 136 || n == 168)) {
      size_t count = length / n < 12 ? length / n : 12;
      (n == 136 ? keccak_one136 : keccak_one168)(s, in, count);
      n *= count;
    } else {
      n = length < n ? length : n;
      add_bytes(s, at, in, n);
      at += n;
      if (at == rate)
        keccak_one(s), at = 0;
    }
    in += n, length -= n;
  }
  return at;
}

INLINE size_t squeeze_at(uint64_t *s, size_t rate, size_t at, uint64_t domain, size_t begun, uint8_t *out, size_t length) {
  if (!begun) {
    s[at / 8] ^= domain << at % 8 * 8;
    s[rate / 8 - 1] ^= (uint64_t)1 << 63;
    at = rate;
  }
  while (length > 0) {
    if (at == rate)
      keccak_one(s), at = 0;
    size_t n = rate - at < length ? rate - at : length;
#if __BYTE_ORDER__ == __ORDER_BIG_ENDIAN__
    for (size_t i = 0; i < n; i++)
      out[i] = (uint8_t)(s[(at + i) / 8] >> (at + i) % 8 * 8);
#else
    memcpy(out, (const uint8_t *)s + at, n);
#endif
    at += n, out += n, length -= n;
  }
  return at;
}

void T(sha3_absorb)(fastpq_sha3 *h, const uint8_t *in, size_t length) {
  size_t at = absorb_at(h->state, h->rate, h->at, in, length);
  h->at = (unsigned)at;
}

void T(sha3_squeeze)(fastpq_sha3 *h, uint8_t *out, size_t length) {
  size_t at = squeeze_at(h->state, h->rate, h->at, h->domain, h->squeezing, out, length);
  h->at = (unsigned)at, h->squeezing = 1;
}
