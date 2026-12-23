/* The pool of Keccak states: portable defaults, and the macros used by plans.h. */
#include <string.h>
#include "machine.h"
#include "plans.h"

#ifndef POOL_WORD
#define POOL_WORD(i, j) ((i) * POOL_W + (j))
#endif
#ifndef POOL_PLAN
#define POOL_PLAN TARGET
#endif
#ifndef keccak_one
#define keccak_one136 fastpq_keccak_one136_portable
#define keccak_one168 fastpq_keccak_one168_portable
static void keccak_one(uint64_t s[25]) {
  static const uint8_t nothing[136];
  keccak_one136(s, nothing, 1);
}
#endif

/* With POOL_LONE slot 0 is 25 consecutive words, slot W is an additional state outside the pool, and each is preceded by 26 spare words. */
#ifdef POOL_LONE
enum { LONE_AT = 26, SLOTS_AT = 80 };
#else
enum { LONE_AT = 0, SLOTS_AT = 0 };
#endif
typedef struct {
  _Alignas(64) uint64_t words[SLOTS_AT + 32 * POOL_W];
  uint8_t out[(POOL_W + 1) * STRIDE];
} pool;
#define SLOTS (P->words + SLOTS_AT)

static const _Alignas(64) uint8_t zeros[5 * 136];

INLINE uint64_t word_from(const uint8_t *p) {
  uint64_t w;
  memcpy(&w, p, 8);
#if __BYTE_ORDER__ == __ORDER_BIG_ENDIAN__
  w = __builtin_bswap64(w);
#endif
  return w;
}

INLINE void bytes_from(uint8_t *p, const uint64_t *s, int words) {
#if __BYTE_ORDER__ == __ORDER_BIG_ENDIAN__
  for (int i = 0; i < 8 * words; i++)
    p[i] = (uint8_t)(s[i / 8] >> i % 8 * 8);
#else
  edge_copy(p, s, 8 * (size_t)words);
#endif
}

SHARED void slot_out(uint64_t lone[25], const uint64_t *s, int j) {
  for (int i = 0; i < 25; i++)
    lone[i] = s[POOL_WORD(i, j)];
}

INLINE uint64_t seed_word(int i, const uint8_t *seed, uint64_t tail, int words, int rate) {
  return i < words ? word_from(seed + 8 * i) : (i == words ? tail : 0) | (uint64_t)(8 * i + 8 == rate) << 63;
}

INLINE void seed_slots(uint64_t *s, size_t mask, const uint8_t *seed, const uint64_t *tail, int words, int rate) {
#pragma GCC unroll 8
  for (int j = 0; j < POOL_W; j++)
    if (mask >> j & 1) {
#pragma GCC unroll 25
      for (int i = 0; i < 25; i++)
        s[POOL_WORD(i, j)] = seed_word(i, seed, tail ? tail[j] : 0, words, rate);
    }
}

INLINE void seed_lone(uint64_t *s, const uint8_t *seed, uint64_t tail, int words, int rate) {
#pragma GCC unroll 25
  for (int i = 0; i < 25; i++)
    s[i] = seed_word(i, seed, tail, words, rate);
}

#define SEEDING(words, rate)                                                                                \
  SHARED void seed##words##_##rate(uint64_t *s, size_t mask, const uint8_t *seed, const uint64_t *tail) {   \
    seed_slots(s, mask, seed, tail, words, rate);                                                           \
  }                                                                                                         \
  SHARED void lone_seed##words##_##rate(uint64_t *s, const uint8_t *seed, uint64_t tail) { seed_lone(s, seed, tail, words, rate); }
SEEDING(4, 72) SEEDING(4, 136) SEEDING(4, 168) SEEDING(8, 72) SEEDING(8, 136)
SHARED void clear_slots(uint64_t *s, size_t mask) { seed_slots(s, mask, 0, 0, 0, 0); }
#ifndef keccak_clear
#define keccak_seed4_72 seed4_72
#define keccak_seed4_136 seed4_136
#define keccak_seed4_168 seed4_168
#define keccak_seed8_72 seed8_72
#define keccak_seed8_136 seed8_136
#define keccak_clear clear_slots
#endif

#ifndef keccak_chain1
/* Permutes the slots one after another. */
SHARED void run_slots(int n, int words, uint64_t *s, uint8_t *out, const uint8_t *in0, const uint8_t *in1, size_t count, size_t step) {
  for (int j = 0; j < n; j++) {
    _Alignas(64) uint64_t lone[32], *state = POOL_W == 1 ? s : lone;
    if (POOL_W > 1)
      slot_out(lone, s, j);
    for (size_t b = 0; b < count; b++) {
      keccak_one136(state, j == 0 ? in0 + 136 * b : j == 1 ? in1 + 136 * b : zeros, 1);
      bytes_from(out + j * STRIDE + b * step, state, words);
    }
    for (int i = 0; POOL_W > 1 && i < 25; i++)
      s[POOL_WORD(i, j)] = lone[i];
    if (POOL_W > 1)
      edge_wipe(lone, sizeof lone);
  }
}
#define keccak_run1(...) run_slots(1, 21, __VA_ARGS__)
#define keccak_run2(...) run_slots(2, 21, __VA_ARGS__)
#define keccak_run3(...) run_slots(3, 21, __VA_ARGS__)
#define keccak_run4(...) run_slots(4, 21, __VA_ARGS__)
#define keccak_run8(...) run_slots(8, 21, __VA_ARGS__)
#define keccak_chain1(s, out, in0, count) run_slots(1, 8, s, out, in0, 0, count, 0)
#define keccak_chain2(s, out, in0, in1, count) run_slots(2, 8, s, out, in0, in1, count, 0)
#endif

/* A plan is a list of the macros below, on the pool P, and of steps that the top level defines, such as TAKE_G(slot, at) or
 * KEY_ROW(i), together with the names of seeds and of the blocks of chains, such as RHO and H(b).
 *
 * OUT(slot, at)        the slot's output from byte at on; slot W names a spare area
 * SEED(A_R, mask, seed, tails)  keccak_seedA_R; a tail is the bytes of an index, then the domain byte. Kind _state: dsa.h
 * CLEAR(mask)          starts a chain
 * RUN, CHAIN1, CHAIN2  the calls of machine.h, with output at byte at
 * MOVE(slot, at, to)   saves a block of output in the spare area, before a call overwrites it
 * WIPE(slot, bytes)    clears all output that was written while the slot held a secret
 * With POOL_LONE, STATE(0) is slot 0 and STATE(W) the state outside the pool. LONE_SEED and LONE_CLEAR initialize either, LONE
 * permutes the second alone, COPY copies the output of either to the spare area, and a step NAME_WITH absorbs a block into
 * either, passed as RIDER(slot, in). */
#define PLAN(name) PLAN_OF(POOL_PLAN, name)
#define PLAN_OF(pool, name) PLAN_NAMED(pool, name)
#define PLAN_NAMED(pool, name) PLAN_##pool##_##name
#define OUT(slot, at) (P->out + (slot) * STRIDE + (at))
#define ZEROS zeros
#define SEED(kind, mask, seed, ...)                                   \
  {                                                                   \
    static const _Alignas(POOL_W > 4 ? 64 : POOL_W > 2 ? 32 : 16) uint64_t tail[POOL_W] = {__VA_ARGS__};  \
    keccak_seed##kind(SLOTS, mask, seed, tail);                        \
  }
#define CLEAR(mask) keccak_clear(SLOTS, mask);
#define RUN(width, at, count, step, in0, in1) keccak_run##width(SLOTS, OUT(0, at), in0, in1, count, step);
#define CHAIN1(at, count, in0) keccak_chain1(SLOTS, OUT(0, at), in0, count);
#define CHAIN2(at, count, in0, in1) keccak_chain2(SLOTS, OUT(0, at), in0, in1, count);
#define MOVE(slot, at, to) edge_copy(OUT(POOL_W, to), OUT(slot, at), 136);
#define STATE(slot) (P->words + ((slot) ? LONE_AT : SLOTS_AT))
#define LONE_SEED(kind, slot, seed, tail) lone_seed##kind(STATE(slot), seed, tail);
#define LONE_CLEAR(slot) memset(STATE(slot), 0, 200);
#define LONE(in) keccak_one136(STATE(POOL_W), in, 1);
#define COPY(slot, to, bytes) bytes_from(OUT(POOL_W, to), STATE(slot), (bytes) / 8);
#define RIDER(slot, in) STATE(slot) - 26, in
#define WIPE_STATES() edge_wipe(P->words, sizeof P->words);
#define WIPE(slot, bytes) edge_wipe(OUT(slot, 0), bytes);

/* The last block of a chain: the final bytes of a string of length bytes that ends at end, the domain bits and the padding. */
INLINE void pad(uint8_t block[136], const uint8_t *end, size_t length, uint8_t domain) {
  size_t left = length % 136;
  memcpy(block, end - left, left);
  memset(block + left, 0, 136 - left);
  block[left] = domain;
  block[135] |= 0x80;
}
