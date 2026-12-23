/* The ML-KEM routines of gen/kem_x86.py, for the target KEM_X86. */
#ifndef KEM_X86
#define KEM_X86 TARGET
#endif
#define KEM_DECLARE_(t) KEM_DECLARE(t)
KEM_DECLARE_(KEM_X86)
#define KEM(name) KEM_(name, KEM_X86)
#define KEM_(name, t) KEM__(name, t)
#define KEM__(name, t) fastpq_kem_##name##_##t
#define KEM_HAT_BOUND 14800
#define KEM_KEY_FACTOR 1
#define kem_sample KEM(sample)
#define kem_prepare KEM(prepare)
#define kem_pack12 KEM(pack12)
#define kem_unpack12 KEM(unpack12)
void KEM(key_row)(uint8_t *bytes, const kem_poly *a, const kem_factor *b, const kem_poly *e, size_t k);
void KEM(select)(uint8_t *out, const uint8_t *key, const uint8_t *other, const uint8_t *c, const uint8_t *c2, size_t size);
#define KEM_SET(k, size)                                                                                              \
  INLINE void key_row##k(uint8_t *bytes, const kem_poly *a, const kem_factor *b, const kem_poly *e) {                 \
    KEM(key_row)(bytes, a, b, e, k);                                                                                  \
  }                                                                                                                   \
  INLINE void select##k(uint8_t *out, const uint8_t *key, const uint8_t *other, const uint8_t *c, const uint8_t *c2) { \
    KEM(select)(out, key, other, c, c2, size);                                                                        \
  }
KEM_SET(2, 768) KEM_SET(3, 1088) KEM_SET(4, 1568)
#ifdef KEM_WHOLE
/* With 512-bit registers a polynomial stays in registers: compressD is encrypt_u or encrypt_v, recoverD is decrypt. */
#define kem_noise_ntt2 KEM(noise_ntt2)
#define kem_noise_ntt3 KEM(noise_ntt3)
#define kem_noise_prepare2 KEM(noise_prepare2)
#define kem_noise_prepare3 KEM(noise_prepare3)
#define kem_expand_ntt10 KEM(expand_ntt10)
#define kem_expand_ntt11 KEM(expand_ntt11)
#define kem_expand_prepare10 KEM(expand_prepare10)
#define kem_expand_prepare11 KEM(expand_prepare11)
#define KEM_ROW(name) void KEM(name)(uint8_t *out, const kem_poly *a, const kem_factor *b, const uint8_t *in, const uint8_t *m, size_t k);
KEM_ROW(compress10) KEM_ROW(compress11) KEM_ROW(compress4) KEM_ROW(compress5) KEM_ROW(recover4) KEM_ROW(recover5)
#define KEM_ENCRYPT(d, k, c, a, b, noise, m, tmp) ((void)(tmp), KEM(compress##d)(c, a, b, noise, m, k))
#define KEM_DECRYPT(d, k, m, a, b, v, tmp) ((void)(tmp), KEM(recover##d)(m, a, b, v, 0, k))
#else
/* With 256-bit registers the polynomial is kept in tmp between routines, and small coefficients as bytes in tmp + 1. Both use
 * orders defined by the generator (turned, byte_order), whose comments in asm/ give the bounds.
 * bytesE, bytes16    noise as 256 signed bytes; bytes16 is 16 times noise with eta = 2.
 * widenE, unpackD    the first layer of the NTT, of such bytes or of Decompress of 32 D bytes.
 * forward            the other six layers; the result is in the order of FIPS 203, within HAT.
 * row_inverse        the row and its inverse NTT, except for the last multiplication and, with AVX2, the last layer.
 * compressD          completes it, adds the bytes in tmp + 1 and, for D = 4 or 5, the message; compresses and encodes.
 * recoverD           completes it and subtracts it from v; recover4 uses tmp + 1. */
#define KEM_STEP(name) void KEM(name)(kem_poly *out, const void *in);
KEM_STEP(bytes2) KEM_STEP(bytes3) KEM_STEP(bytes16) KEM_STEP(widen2) KEM_STEP(widen3) KEM_STEP(unpack10) KEM_STEP(unpack11)
KEM_STEP(forward)
void KEM(row_inverse)(kem_poly *tmp, const kem_poly *a, const kem_factor *b, size_t k);
#define KEM_ROW(d) void KEM(compress##d)(uint8_t *bytes, const kem_poly *tmp, const uint8_t *m);
KEM_ROW(10) KEM_ROW(11) KEM_ROW(4) KEM_ROW(5)
void KEM(recover4)(uint8_t *m, const uint8_t *v, kem_poly *tmp), KEM(recover5)(uint8_t *m, const uint8_t *v, kem_poly *tmp);
#define kem_noise_ntt2(a, in, tmp) (KEM(bytes2)((tmp) + 1, in), KEM(widen2)(tmp, (tmp) + 1), KEM(forward)(a, tmp))
#define kem_noise_prepare2(b, in, tmp) (kem_noise_ntt2((tmp) + 1, in, tmp), kem_prepare(b, (tmp) + 1))
#define kem_noise_ntt3(a, in, tmp) (KEM(bytes3)((tmp) + 1, in), KEM(widen3)(tmp, (tmp) + 1), KEM(forward)(a, tmp))
#define kem_noise_prepare3(b, in, tmp) (kem_noise_ntt3((tmp) + 1, in, tmp), kem_prepare(b, (tmp) + 1))
#define kem_expand_ntt10(a, in, tmp) (KEM(unpack10)(tmp, in), KEM(forward)(a, tmp))
#define kem_expand_prepare10(b, in, tmp) (kem_expand_ntt10((tmp) + 1, in, tmp), kem_prepare(b, (tmp) + 1))
#define kem_expand_ntt11(a, in, tmp) (KEM(unpack11)(tmp, in), KEM(forward)(a, tmp))
#define kem_expand_prepare11(b, in, tmp) (kem_expand_ntt11((tmp) + 1, in, tmp), kem_prepare(b, (tmp) + 1))
#define KEM_ENCRYPT(d, k, c, a, b, noise, m, tmp) \
  (KEM(bytes16)((tmp) + 1, noise), KEM(row_inverse)(tmp, a, b, k), KEM(compress##d)(c, tmp, m))
#define KEM_DECRYPT(d, k, m, a, b, v, tmp) (KEM(row_inverse)(tmp, a, b, k), KEM(recover##d)(m, v, tmp))
#endif
#define kem_key_row2 key_row2
#define kem_encrypt_u2(c, a, b, noise, tmp) KEM_ENCRYPT(10, 2, c, a, b, noise, 0, tmp)
#define kem_encrypt_v2(c, a, b, noise, m, tmp) KEM_ENCRYPT(4, 2, c, a, b, noise, m, tmp)
#define kem_decrypt2(m, a, b, v, tmp) KEM_DECRYPT(4, 2, m, a, b, v, tmp)
#define kem_select2 select2
#define kem_key_row3 key_row3
#define kem_encrypt_u3(c, a, b, noise, tmp) KEM_ENCRYPT(10, 3, c, a, b, noise, 0, tmp)
#define kem_encrypt_v3(c, a, b, noise, m, tmp) KEM_ENCRYPT(4, 3, c, a, b, noise, m, tmp)
#define kem_decrypt3(m, a, b, v, tmp) KEM_DECRYPT(4, 3, m, a, b, v, tmp)
#define kem_select3 select3
#define kem_key_row4 key_row4
#define kem_encrypt_u4(c, a, b, noise, tmp) KEM_ENCRYPT(11, 4, c, a, b, noise, 0, tmp)
#define kem_encrypt_v4(c, a, b, noise, m, tmp) KEM_ENCRYPT(5, 4, c, a, b, noise, m, tmp)
#define kem_decrypt4(m, a, b, v, tmp) KEM_DECRYPT(5, 4, m, a, b, v, tmp)
#define kem_select4 select4
