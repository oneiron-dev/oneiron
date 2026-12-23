/* Code shared by the parameter sets of ML-DSA. */
#include "machine_dsa.h"
#include "plans_dsa.h"
#define NOINLINE __attribute__((noinline))

/* In signing, calls of width DSA_RIDE generate masks in the slots that a chain leaves free, up to DSA_AHEAD masks beyond those
 * of the next attempt. DSA_LONE is the narrowest width. */
#ifndef DSA_RIDE
#if POOL_W > 4
#define DSA_RIDE 4
#else
#define DSA_RIDE POOL_W
#endif
#endif
#ifndef DSA_AHEAD
#define DSA_AHEAD (DSA_RIDE > 2 ? DSA_RIDE - 2 : 0)
#endif
#ifndef DSA_LONE
#define DSA_LONE 1
#endif

/* A routine interleaved with a job; for tests, the job followed by the routine. */
#ifdef DSA_CARRY_IN_C
#define WITH(name, job, ...) (keccak_one136((job)->s, (job)->in, 1), bytes_from((job)->out, (job)->s, 21), DSA(RING, name)(__VA_ARGS__))
#else
#define WITH(name, job, ...) DSA(RING, JOIN(name, _with))(__VA_ARGS__, (job)->s, (job)->in, (job)->out)
#endif

/* A sampler that needs more bytes continues from a copy of its slot. */
typedef struct {
  _Alignas(64) uint64_t s[32];
  uint8_t bytes[256];
} further;

static const uint8_t *next_block(further *more) {
  keccak_one(more->s);
  bytes_from(more->bytes, more->s, 21);
  return more->bytes;
}

/* An entry of the matrix, from five or six blocks: FIPS 204, appendix C, allows a limit of 894 bytes or more. The five blocks
 * start at block at of the slot's output and wrap around. */
INLINE int entry(int32_t *a, const pool *P, size_t slot, size_t at) {
  size_t count = DSA(SAMPLE, sample)(FRESH(a, 1024), OUT(slot, 168 * at), 5 - at, 0);
  if (at)
    count = DSA(SAMPLE, sample)(a, OUT(slot, 0), at, count);
  if (count < 256) {
    further more;
    slot_out(more.s, SLOTS, (int)slot);
    count = DSA(SAMPLE, sample)(a, next_block(&more), 1, count);
  }
  return count == 256;
}

/* The challenge, from one or two blocks: appendix C allows a limit of 221 bytes or more. */
static int challenge(uint16_t *offsets, const uint8_t *bytes, const uint64_t *s, int slot, size_t tau) {
  if (DSA(CHALLENGE, challenge)(offsets, bytes, 136, tau))
    return 1;
  further more;
  _Alignas(64) uint8_t both[384]; /* 272 bytes and 64 spare ones, rounded up for edge_wipe */
  slot_out(more.s, s, slot);
  memcpy(both, bytes, 136);
  memcpy(both + 136, next_block(&more), 136);
  int found = (int)DSA(CHALLENGE, challenge)(offsets, both, 272, tau);
  edge_wipe(&more, sizeof more); /* in signing, c~ depends on the secrets */
  edge_wipe(both, sizeof both);
  return found;
}

/* The coefficients of c. */
static void spread(int8_t c[256], const uint16_t *offsets, size_t tau) {
  memset(c, 0, 256);
  for (size_t n = 0; n < tau; n++)
    c[-offsets[n] & 255] = offsets[n] > 256 ? -1 : 1;
}

/* Copies five blocks of 136 bytes, stored 168 bytes apart starting at block at and wrapping around, into contiguous memory. */
INLINE void join_blocks(uint8_t *out, const uint8_t *in, int at) {
  for (int b = 0; b < 5; b++)
    edge_copy(out + 136 * b, in + 168 * ((at + b) % 5), 136);
}

/* Pads a string of length bytes in place for SHAKE256. */
INLINE void end_at(uint8_t *bytes, size_t length) {
  size_t end = (length / 136 + 1) * 136;
  memset(bytes + length, 0, end - length);
  bytes[length] = 0x1f;
  bytes[end - 1] |= 0x80;
}

static void forget(uint8_t *p, size_t n) {
  memset(p, 0, n);
  __asm__ volatile("" : : "r"(p) : "memory");
}

/* The seed of kind _state: a SHAKE256 state with the last block absorbed but not yet permuted. Messages are treated as public. */
INLINE void keccak_seed_state(uint64_t *s, size_t mask, const uint64_t *state, const uint64_t *tail) {
  (void)tail;
  for (int i = 0; i < 25; i++)
    s[POOL_WORD(i, __builtin_ctzll(mask))] = state[i];
}

/* Such a state for a string of fewer than 136 bytes. */
INLINE void short_state(uint64_t state[25], const uint8_t *bytes, size_t length) {
  uint8_t block[136];
  pad(block, bytes + length, length, 0x1f);
  for (int i = 0; i < 25; i++)
    state[i] = i < 17 ? word_from(block + 8 * i) : 0;
}

static void absorb(uint64_t state[25], const uint8_t *in, size_t blocks) {
  for (size_t n; blocks; blocks -= n, in += 136 * n)
    keccak_one136(state, in, n = blocks < 12 ? blocks : 12);
}

/* Such a state for tr, the domain byte, the length of the context, the context and the message. */
static void message_state(uint64_t state[25], const uint8_t *tr, int domain, const uint8_t *context, size_t context_length,
                                     const uint8_t *text, size_t length) {
  uint8_t head[136 * 3];
  size_t n = 66 + context_length, part = 135 - (n + 135) % 136, left = length;
  if (!length)
    text = head; /* text may be null */
  memcpy(head, tr, 64);
  head[64] = (uint8_t)domain, head[65] = (uint8_t)context_length;
  if (context_length)
    memcpy(head + 66, context, context_length);
  part = left < part ? left : part;
  if (part)
    memcpy(head + n, text, part);
  n += part, left -= part;
  if (n < 136) {
    short_state(state, head, n);
    return;
  }
  uint8_t last[136];
  memset(state, 0, 200);
  keccak_one136(state, head, n / 136);
  absorb(state, text + part, left / 136);
  if (n % 136)
    pad(last, head + n, n, 0x1f);
  else
    pad(last, text + length, left, 0x1f);
  add_bytes(state, 0, last, 136);
}

int T(mldsa_mu)(uint8_t *mu, const uint8_t *tr, int domain, const uint8_t *context, size_t context_length, const uint8_t *text, size_t length) {
  _Alignas(64) uint64_t state[25];
  if (context_length > 255 || (unsigned)domain > 1)
    return 0;
  message_state(state, tr, domain, context, context_length, text, length);
  keccak_one(state);
  bytes_from(mu, state, 8);
  return 1;
}

/* Algorithms 20 and 21, with the hints of each polynomial as a bitmap of 32 bytes. */
static void pack_hints(uint8_t *y, const uint8_t *bits, size_t k, size_t omega) {
  size_t n = 0;
  memset(y, 0, omega);
  for (size_t i = 0; i < k; i++) {
    for (size_t at = 0; at < 256; at += 64)
      for (uint64_t word = word_from(bits + 32 * i + at / 8); word; word &= word - 1)
        y[n++] = (uint8_t)(at + (size_t)__builtin_ctzll(word));
    y[omega + i] = (uint8_t)n;
  }
}

static int unpack_hints(uint8_t *bits, const uint8_t *y, size_t k, size_t omega) {
  size_t n = 0;
  memset(bits, 0, 32 * k);
  for (size_t i = 0; i < k; i++) {
    if (y[omega + i] < n || y[omega + i] > omega)
      return 0;
    for (size_t first = n; n < y[omega + i]; n++) {
      if (n > first && y[n - 1] >= y[n])
        return 0;
      bits[32 * i + y[n] / 8] |= (uint8_t)(1 << y[n] % 8);
    }
  }
  for (; n < omega; n++)
    if (y[n])
      return 0;
  return 1;
}
