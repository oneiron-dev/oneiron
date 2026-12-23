/* Portable defaults for the ML-KEM routines, and the sampling of the matrix. */
#ifndef kem_sample
#define KEM_HAT_BOUND 4095
#define kem_sample fastpq_kem_sample_portable
#define kem_prepare fastpq_kem_prepare_portable
#define kem_pack12 fastpq_kem_pack12_portable
#define kem_unpack12 fastpq_kem_unpack12_portable
#define kem_noise_ntt2 fastpq_kem_noise_ntt2_portable
#define kem_noise_ntt3 fastpq_kem_noise_ntt3_portable
#define kem_noise_prepare2 fastpq_kem_noise_prepare2_portable
#define kem_noise_prepare3 fastpq_kem_noise_prepare3_portable
#define kem_expand_prepare10 fastpq_kem_expand_prepare10_portable
#define kem_expand_prepare11 fastpq_kem_expand_prepare11_portable
#define kem_key_row2 fastpq_kem_key_row2_portable
#define kem_encrypt_u2 fastpq_kem_encrypt_u2_portable
#define kem_encrypt_v2 fastpq_kem_encrypt_v2_portable
#define kem_decrypt2 fastpq_kem_decrypt2_portable
#define kem_select2 fastpq_kem_select2_portable
#define kem_key_row3 fastpq_kem_key_row3_portable
#define kem_encrypt_u3 fastpq_kem_encrypt_u3_portable
#define kem_encrypt_v3 fastpq_kem_encrypt_v3_portable
#define kem_decrypt3 fastpq_kem_decrypt3_portable
#define kem_select3 fastpq_kem_select3_portable
#define kem_key_row4 fastpq_kem_key_row4_portable
#define kem_encrypt_u4 fastpq_kem_encrypt_u4_portable
#define kem_encrypt_v4 fastpq_kem_encrypt_v4_portable
#define kem_decrypt4 fastpq_kem_decrypt4_portable
#define kem_select4 fastpq_kem_select4_portable
#endif

#ifndef KEM_WITH
#define THEN_PERMUTE(call, state, block) (call, keccak_one136((state) + 26, block, 1))
#define kem_encrypt_u2_with(o, a, b, n, t, state, block) THEN_PERMUTE(kem_encrypt_u2(o, a, b, n, t), state, block)
#define kem_encrypt_v2_with(o, a, b, n, m, t, state, block) THEN_PERMUTE(kem_encrypt_v2(o, a, b, n, m, t), state, block)
#define kem_decrypt2_with(o, a, b, v, t, state, block) THEN_PERMUTE(kem_decrypt2(o, a, b, v, t), state, block)
#define kem_encrypt_u3_with(o, a, b, n, t, state, block) THEN_PERMUTE(kem_encrypt_u3(o, a, b, n, t), state, block)
#define kem_encrypt_v3_with(o, a, b, n, m, t, state, block) THEN_PERMUTE(kem_encrypt_v3(o, a, b, n, m, t), state, block)
#define kem_decrypt3_with(o, a, b, v, t, state, block) THEN_PERMUTE(kem_decrypt3(o, a, b, v, t), state, block)
#define kem_encrypt_u4_with(o, a, b, n, t, state, block) THEN_PERMUTE(kem_encrypt_u4(o, a, b, n, t), state, block)
#define kem_encrypt_v4_with(o, a, b, n, m, t, state, block) THEN_PERMUTE(kem_encrypt_v4(o, a, b, n, m, t), state, block)
#define kem_decrypt4_with(o, a, b, v, t, state, block) THEN_PERMUTE(kem_decrypt4(o, a, b, v, t), state, block)
#endif

/* Further blocks for an entry of the matrix, needed about once in 120 entries. */
SHARED void kem_more(kem_poly *a, size_t count, const pool *P, size_t slot) {
  _Alignas(64) uint64_t lone[25];
  uint8_t bytes[168 + 64];
  slot_out(lone, SLOTS, slot);
  while (count < 256) {
    keccak_one(lone);
    bytes_from(bytes, lone, 21);
    count = kem_sample(a, bytes, 1, count);
  }
}

/* Entries of the matrix, each from three blocks. A byte of list holds an index into the matrix and a slot plus 1. list is a constant
 * and the loop is unrolled, so that no address comes from a load (README, Secrets). */
INLINE void kem_entries(kem_poly *matrix, const pool *P, size_t at, uint64_t list) {
#pragma GCC unroll 8
  for (int n = 0; n < 8; n++, list >>= 8)
    if (list) {
      size_t count = kem_sample(FRESH(matrix + (list >> 4 & 15), 512), OUT((list & 15) - 1, at), 3, 0);
      if (count < 256)
        kem_more(matrix + (list >> 4 & 15), count, P, (list & 15) - 1);
    }
}
