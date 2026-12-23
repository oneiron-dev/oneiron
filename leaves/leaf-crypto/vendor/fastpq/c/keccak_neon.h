/* The pool of gen/keccak_a64.py for the target KECCAK_NEON. Two slots, the pair, are interleaved word by word; the others are 25
 * consecutive words each, 26 words apart, and come first. Seeding and clearing use the C code of pool.h. */
#include <string.h>
#define KECCAK__(name, core) fastpq_keccak_##name##_##core
#define KECCAK_(name, core) KECCAK__(name, core)
#define KECCAK(name) KECCAK_(name, KECCAK_NEON)
#define KECCAK_DECLARE_AS(t) KECCAK_DECLARE(t)
KECCAK_DECLARE_AS(KECCAK_NEON)
#define keccak_one136 KECCAK(one136)
#define keccak_one168 KECCAK(one168)
#define keccak_run3 KECCAK(run3)
#if POOL_W == 4
#define keccak_run4 KECCAK(run4)
#endif

static void keccak_one(uint64_t s[25]) {
  static const uint8_t nothing[136];
  keccak_one136(s, nothing, 1);
}
#define keccak_one keccak_one

#ifdef KECCAK_PAIR_FIRST
/* Slots 0 and 1 are the pair, and every call permutes at least these two. */
#define POOL_WORD(i, j) ((j) == 2 ? (i) : 26 + 2 * (i) + (j))
#define keccak_run2 KECCAK(run2)
#define keccak_chain1 KECCAK(chain1)
#define DSA_LONE 2
#else
/* Slot 0 is a lone state at the start of the pool. */
#define POOL_LONE
#define POOL_WORD(i, j) ((j) == 0 ? (i) : (j) == 3 ? 26 + (i) : 26 * (POOL_W - 2) + 2 * (i) + (j) - 1)
INLINE void keccak_chain1(uint64_t *s, uint8_t *out, const uint8_t *in0, size_t count) {
  keccak_one136(s, in0, count);
  edge_copy(out, s, 64);
}
#define keccak_chain1 keccak_chain1

INLINE void keccak_run1(uint64_t *s, uint8_t *out, const uint8_t *in0, const uint8_t *in1, size_t count, size_t step) {
  (void)in1;
  for (size_t i = 0; i < count; i++) {
    keccak_one136(s, in0 + 136 * i, 1);
    edge_copy(out + step * i, s, 168);
  }
}
#define keccak_run1 keccak_run1
#endif
