/* The ML-KEM routines for Neon. An NTT takes two routines and an inverse NTT three, with 256 words in tmp between them.
 * The comments in asm/aarch64/kem_neon.S give the bounds of these words.
 *
 * noiseE, expandD      the polynomial from its bytes, and three layers of the NTT; noise3 takes scratch
 * to_order, to_factor  the other four layers, in the order of FIPS 203 in place, or as a factor
 * rowK, middle         the row and four layers of the inverse; three more, in place
 * finish_uD, _vD, _mD  the last multiplication of the inverse, then noise (u), noise and m (v) or the bytes of v (m), and the encoding
 * rowK_with absorbs a block into a lone Keccak state and starts its permutation, which middle_with completes. */
KEM_DECLARE(neon)
#define NEON(name) fastpq_kem_##name##_neon
void NEON(noise2)(kem_poly *, const uint8_t *), NEON(noise3)(kem_poly *, const uint8_t *, kem_poly *);
void NEON(expand10)(kem_poly *, const uint8_t *), NEON(expand11)(kem_poly *, const uint8_t *);
void NEON(to_order)(kem_poly *), NEON(to_factor)(kem_factor *, const kem_poly *);
void NEON(middle)(kem_poly *), NEON(middle_with)(kem_poly *, uint64_t *);
#define KEM_NEON_ROW(k, du, dv)                                                                      \
  void NEON(row##k)(kem_poly *, const kem_poly *, const kem_factor *);                               \
  void NEON(row##k##_with)(kem_poly *, const kem_poly *, const kem_factor *, uint64_t *, const uint8_t *); \
  void NEON(finish_u##du)(uint8_t *, const kem_poly *, const uint8_t *);                             \
  void NEON(finish_v##dv)(uint8_t *, const kem_poly *, const uint8_t *, const uint8_t *);            \
  void NEON(finish_m##dv)(uint8_t *, const kem_poly *, const uint8_t *);
KEM_NEON_ROW(2, 10, 4) KEM_NEON_ROW(3, 10, 4) KEM_NEON_ROW(4, 11, 5)
#define NEON_ROW(k, tmp, a, b) NEON(row##k)(tmp, a, b), NEON(middle)(tmp)
#define NEON_ROW_WITH(k, tmp, a, b, state, block) NEON(row##k##_with)(tmp, a, b, state, block), NEON(middle_with)(tmp, state)

#define KEM_HAT_BOUND 17600
#define KEM_WITH 1
#define kem_sample NEON(sample)
#define kem_prepare NEON(prepare)
#define kem_pack12 NEON(pack12)
#define kem_unpack12 NEON(unpack12)
#define kem_key_row2 NEON(key_row2)
#define kem_key_row3 NEON(key_row3)
#define kem_key_row4 NEON(key_row4)
#define kem_select2 NEON(select2)
#define kem_select3 NEON(select3)
#define kem_select4 NEON(select4)
#define kem_noise_ntt2(a, bytes, tmp) ((void)(tmp), NEON(noise2)(a, bytes), NEON(to_order)(a))
#define kem_noise_ntt3(a, bytes, tmp) (NEON(noise3)(a, bytes, tmp), NEON(to_order)(a))
#define kem_noise_prepare2(b, bytes, tmp) (NEON(noise2)(tmp, bytes), NEON(to_factor)(b, tmp))
#define kem_noise_prepare3(b, bytes, tmp) (NEON(noise3)(tmp, bytes, (tmp) + 1), NEON(to_factor)(b, tmp))
#define kem_expand_prepare10(b, bytes, tmp) (NEON(expand10)(tmp, bytes), NEON(to_factor)(b, tmp))
#define kem_expand_prepare11(b, bytes, tmp) (NEON(expand11)(tmp, bytes), NEON(to_factor)(b, tmp))
#define kem_encrypt_u2(bytes, a, b, noise, tmp) (NEON_ROW(2, tmp, a, b), NEON(finish_u10)(bytes, tmp, noise))
#define kem_encrypt_v2(bytes, a, b, noise, m, tmp) (NEON_ROW(2, tmp, a, b), NEON(finish_v4)(bytes, tmp, noise, m))
#define kem_decrypt2(m, a, b, v, tmp) (NEON_ROW(2, tmp, a, b), NEON(finish_m4)(m, tmp, v))
#define kem_encrypt_u2_with(bytes, a, b, noise, tmp, state, block) \
  (NEON_ROW_WITH(2, tmp, a, b, state, block), NEON(finish_u10)(bytes, tmp, noise))
#define kem_encrypt_v2_with(bytes, a, b, noise, m, tmp, state, block) \
  (NEON_ROW_WITH(2, tmp, a, b, state, block), NEON(finish_v4)(bytes, tmp, noise, m))
#define kem_decrypt2_with(m, a, b, v, tmp, state, block) \
  (NEON_ROW_WITH(2, tmp, a, b, state, block), NEON(finish_m4)(m, tmp, v))
#define kem_encrypt_u3(bytes, a, b, noise, tmp) (NEON_ROW(3, tmp, a, b), NEON(finish_u10)(bytes, tmp, noise))
#define kem_encrypt_v3(bytes, a, b, noise, m, tmp) (NEON_ROW(3, tmp, a, b), NEON(finish_v4)(bytes, tmp, noise, m))
#define kem_decrypt3(m, a, b, v, tmp) (NEON_ROW(3, tmp, a, b), NEON(finish_m4)(m, tmp, v))
#define kem_encrypt_u3_with(bytes, a, b, noise, tmp, state, block) \
  (NEON_ROW_WITH(3, tmp, a, b, state, block), NEON(finish_u10)(bytes, tmp, noise))
#define kem_encrypt_v3_with(bytes, a, b, noise, m, tmp, state, block) \
  (NEON_ROW_WITH(3, tmp, a, b, state, block), NEON(finish_v4)(bytes, tmp, noise, m))
#define kem_decrypt3_with(m, a, b, v, tmp, state, block) \
  (NEON_ROW_WITH(3, tmp, a, b, state, block), NEON(finish_m4)(m, tmp, v))
#define kem_encrypt_u4(bytes, a, b, noise, tmp) (NEON_ROW(4, tmp, a, b), NEON(finish_u11)(bytes, tmp, noise))
#define kem_encrypt_v4(bytes, a, b, noise, m, tmp) (NEON_ROW(4, tmp, a, b), NEON(finish_v5)(bytes, tmp, noise, m))
#define kem_decrypt4(m, a, b, v, tmp) (NEON_ROW(4, tmp, a, b), NEON(finish_m5)(m, tmp, v))
#define kem_encrypt_u4_with(bytes, a, b, noise, tmp, state, block) \
  (NEON_ROW_WITH(4, tmp, a, b, state, block), NEON(finish_u11)(bytes, tmp, noise))
#define kem_encrypt_v4_with(bytes, a, b, noise, m, tmp, state, block) \
  (NEON_ROW_WITH(4, tmp, a, b, state, block), NEON(finish_v5)(bytes, tmp, noise, m))
#define kem_decrypt4_with(m, a, b, v, tmp, state, block) \
  (NEON_ROW_WITH(4, tmp, a, b, state, block), NEON(finish_m5)(m, tmp, v))
