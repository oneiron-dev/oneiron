/* The pool of gen/keccak_x86.py for the target TARGET, with the seeding routines of KECCAK_SEEDS.
 * seed4 and seed8 handle all rates: byte 0 of their mask selects the slots, and the same bits in byte 1, 2 or 3 select a rate of
 * 72, 136 or 168 bytes. With AVX2, run1 and chain1 work on a copy of slot 0 in words 100 to 124 of the pool, which is not cleared. */
#define KECCAK__(name, t) fastpq_keccak_##name##_##t
#define KECCAK_(name, t) KECCAK__(name, t)
#define KECCAK_DECLARE_(t) KECCAK_DECLARE(t)
KECCAK_DECLARE_(TARGET)
KECCAK_SEED(KECCAK_(seed4, KECCAK_SEEDS));
KECCAK_SEED(KECCAK_(seed8, KECCAK_SEEDS));
#ifndef KECCAK_BOTH
#define KECCAK_BOTH 0
#endif
static const _Alignas(64) uint64_t nothing[17];
#define keccak_clear(s, mask) KECCAK_(seed4, KECCAK_SEEDS)(s, mask, (const uint8_t *)nothing, nothing)
#define keccak_seed4_72(s, mask, seed, tail) KECCAK_(seed4, KECCAK_SEEDS)(s, (mask) * 0x101u, seed, tail)
#define keccak_seed4_136(s, mask, seed, tail) KECCAK_(seed4, KECCAK_SEEDS)(s, (mask) * 0x10001u, seed, tail)
#define keccak_seed4_168(s, mask, seed, tail) KECCAK_(seed4, KECCAK_SEEDS)(s, (mask) * 0x1000001u, seed, tail)
#define keccak_seed8_72(s, mask, seed, tail) KECCAK_(seed8, KECCAK_SEEDS)(s, (mask) * 0x101u, seed, tail)
#define keccak_seed8_136(s, mask, seed, tail) KECCAK_(seed8, KECCAK_SEEDS)(s, (mask) * 0x10001u, seed, tail)
#define keccak_run1 KECCAK_(run1, TARGET)
/* Bits 8 and 9 of count let the wider calls skip an all-zero input; with AVX2 bit 8 skips both. */
#ifdef __clang__
#pragma clang diagnostic ignored "-Wsizeof-array-decay"
#endif
#define NONE(in) (size_t)(sizeof(in) == sizeof zeros) /* no other input is an array of that size */
#define KECCAK_WIDE(name, s, out, in0, in1, count, step) \
  KECCAK_(name, TARGET)(s, out, in0, in1, (count) | (KECCAK_BOTH ? (NONE(in0) & NONE(in1)) << 8 : NONE(in0) << 8 | NONE(in1) << 9), step)
#define keccak_run4(...) KECCAK_WIDE(run4, __VA_ARGS__)
#if POOL_W == 8
#define keccak_run8(...) KECCAK_WIDE(run8, __VA_ARGS__)
#endif
#define keccak_chain1 KECCAK_(chain1, TARGET)
#define keccak_one136 KECCAK_(one136, TARGET)
#define keccak_one168 KECCAK_(one168, TARGET)

static void keccak_one(uint64_t s[25]) { keccak_one136(s, (const uint8_t *)nothing, 1); }
#define keccak_one keccak_one
