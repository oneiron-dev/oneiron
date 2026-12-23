/* ML-KEM for one parameter set: N is 512, 768 or 1024, and K, ETA, DU, DV are those of FIPS 203, table 2.
 * Each operation follows a plan (plans.h), which orders the steps defined here. */
#define EK (384 * K + 32)
#define CT (32 * (DU * K + DV))
#define F(name) T(JOIN(JOIN(mlkem, N), JOIN(_, name)))
#define L(name) JOIN(name, K)
#define CALL_WITH(name, ...) JOIN(name, JOIN(K, _with))(__VA_ARGS__)

/* Values that depend on the encapsulation key alone: the hash, the transposed matrix and t; then those a decapsulation key adds. */
typedef struct {
  uint8_t cpu[32], h[32];
  kem_poly a[K * K], t[K];
} L(public);
typedef struct {
  L(public) pub;
  _Alignas(64) uint8_t z[32];
#ifdef KEM_KEY_FACTOR
  kem_factor s[K];
#else
  kem_poly s[K];
#endif
} L(private);
_Static_assert(sizeof(L(public)) <= sizeof(JOIN(JOIN(fastpq_mlkem, N), _ek)), "");
_Static_assert(sizeof(L(private)) <= sizeof(JOIN(JOIN(fastpq_mlkem, N), _dk)), "");

/* The secrets of a call. Encapsulation uses the fields before e, key generation those before first. */
typedef struct {
  kem_factor y[K];                                     /* s or u, then y */
  kem_poly tmp[2];
  uint8_t mh[64], g[64];                               /* m and h; the result of G */
  kem_poly e[K];                                       /* e in key generation; s or u in decapsulation */
  uint8_t first[136], reject[56], c[(CT + 63) / 64 * 64]; /* the first block of J; its result, padded to a multiple of 64; the re-encrypted ciphertext */
} L(work);

#define ENTRIES(at, list) kem_entries(made->a, P, at, list);

/* 64 ETA bytes of noise. The second block of a stream lies 168 bytes after the first. */
INLINE const uint8_t *L(noise)(uint8_t *at) {
  if (ETA == 3)
    edge_copy(at + 136, at + 168, 56);
  return at;
}

#define SIGMA (w->g + 32)
#define H(b) ((b) < EK / 136 ? ek + 136 * (b) : last)
#define J(b) ((b) == 0 ? w->first : (b) < (32 + CT) / 136 ? ct + (136 * (b) - 32) : last_j)
#define TAKE_J(slot, at) edge_copy(w->reject, OUT(slot, at), 32);
#define WIPE_WORK(bytes)        \
  WIPE_STATES()                 \
  edge_wipe(w, bytes);

/* Algorithms 13 and 16. Row i of t is written to ek as soon as its inputs are available, so that the hash of ek can start.
 * s goes to dk, or to key. */
#define D seed
#define RHO w->g
#define TAKE_G(slot, at) edge_copy(w->g, OUT(slot, at), 64); MADE_PUBLIC(w->g, 32); memcpy(ek + 384 * K, w->g, 32);
#define TAKE_H(slot, at) memcpy(made->h, OUT(slot, at), 32);
#define SECRET(i, slot, at) L(secret)(w, i, L(noise)(OUT(slot, at)), dk, key);
#define ERROR(i, slot, at) JOIN(kem_noise_ntt, ETA)(&w->e[i], L(noise)(OUT(slot, at)), w->tmp);
#define KEY_ROW(i) L(kem_key_row)(ek + 384 * (i), &made->a[i], w->y, &w->e[i]); MADE_PUBLIC(ek + 384 * (i), 384);
#define PAD_H() pad(last, ek + EK, EK, 0x06);

/* Entry i of s, from its encoding. */
INLINE void L(keep)(L(private) * key, int i, const uint8_t *bytes, kem_poly *tmp) {
#ifdef KEM_KEY_FACTOR
  kem_unpack12(tmp, bytes), kem_prepare(&key->s[i], tmp);
#else
  (void)tmp, kem_unpack12(&key->s[i], bytes);
#endif
}

INLINE void L(secret)(L(work) * w, int i, const uint8_t *noise, uint8_t *dk, L(private) * key) {
  JOIN(kem_noise_ntt, ETA)(w->tmp + 1, noise, w->tmp);
  kem_prepare(&w->y[i], w->tmp + 1);
  kem_pack12(dk ? dk + 384 * i : (uint8_t *)w->tmp, w->tmp + 1);
  if (key)
    L(keep)(key, i, (uint8_t *)w->tmp, w->tmp + 1);
}

static void L(generate)(uint8_t *ek, uint8_t *dk, L(private) * key, L(public) * made, const uint8_t *seed) {
  pool P[1];
  L(work) w[1];
  uint8_t last[136];
  PLAN(JOIN(L(kem), _keygen))
  WIPE_WORK(offsetof(L(work), first))
}

void F(keygen)(uint8_t *ek, uint8_t *dk, const uint8_t *seed) {
  L(public) made[1];
  L(generate)(ek, dk, 0, made, seed);
  memcpy(dk + 384 * K, ek, EK);
  memcpy(dk + 384 * K + EK, made->h, 32);
  edge_copy(dk + 384 * K + EK + 32, seed + 32, 32);
}

INLINE void L(decode)(kem_poly *a, const uint8_t *bytes) {
  for (int i = 0; i < K; i++)
    kem_unpack12(&a[i], bytes + 384 * i);
}

/* The same; returns whether the modulus check passes. */
INLINE int L(unpack)(kem_poly *t, const uint8_t *bytes) {
  size_t above = 0;
  for (int i = 0; i < K; i++)
    above |= kem_unpack12(&t[i], bytes + 384 * i);
  return !above;
}

void F(keygen_prepared)(uint8_t *ek, JOIN(JOIN(fastpq_mlkem, N), _dk) * p, const uint8_t *seed) {
  L(private) *key = (L(private) *)p;
  L(generate)(ek, 0, key, &key->pub, seed);
  L(decode)(key->pub.t, ek);
  edge_copy(key->z, seed + 32, 32);
}

#undef RHO
#define RHO (ek + 384 * K)
static void L(prepare)(L(public) * made, const uint8_t *ek) {
  pool P[1];
  uint8_t last[136];
  PAD_H()
  PLAN(JOIN(L(kem), _prepare))
}

int F(prepare_ek)(JOIN(JOIN(fastpq_mlkem, N), _ek) * p, const uint8_t *ek) {
  L(public) *made = (L(public) *)p;
  if (!L(unpack)(made->t, ek))
    return 0;
  L(prepare)(made, ek);
  return 1;
}

int F(prepare_dk)(JOIN(JOIN(fastpq_mlkem, N), _dk) * p, const uint8_t *dk) {
  L(private) *key = (L(private) *)p;
  const uint8_t *ek = dk + 384 * K;
  L(prepare)(&key->pub, ek);
  if (memcmp(key->pub.h, ek + EK, 32))
    return 0;
  L(decode)(key->pub.t, ek);
  edge_copy(key->z, ek + EK + 32, 32);
  kem_poly tmp[1];
  for (int i = 0; i < K; i++)
    L(keep)(key, i, dk + 384 * i, tmp);
  edge_wipe(tmp, sizeof tmp);
  return 1;
}

/* Algorithms 14 and 17. The ciphertext goes to c. */
#undef TAKE_G
#undef TAKE_H
#define M w->mh
#define TAKE_G(slot, at) edge_copy(w->g, OUT(slot, at), 64);
#define TAKE_H(slot, at) memcpy(w->mh + 32, OUT(slot, at), 32);
#define FACTOR(i, slot, at) JOIN(kem_noise_prepare, ETA)(&w->y[i], L(noise)(OUT(slot, at)), w->tmp);
#define ROW_U_WITH(i, noise, ...) \
  CALL_WITH(kem_encrypt_u, c + 32 * DU * (i), &made->a[(i) * K], w->y, noise, w->tmp, RIDER(__VA_ARGS__));
#define ROW_V_WITH(i, noise, ...) \
  CALL_WITH(kem_encrypt_v, c + 32 * DU * K, made->t, w->y, noise, w->mh, w->tmp, RIDER(__VA_ARGS__));
#define ROW_U(i, noise) L(kem_encrypt_u)(c + 32 * DU * (i), &made->a[(i) * K], w->y, noise, w->tmp);
#define ROW_V(i, noise) L(kem_encrypt_v)(c + 32 * DU * K, made->t, w->y, noise, w->mh, w->tmp);

int F(encaps)(uint8_t *c, uint8_t *key, const uint8_t *ek, const uint8_t *m) {
  pool P[1];
  L(work) w[1];
  L(public) made[1];
  uint8_t last[136];
  if (!L(unpack)(made->t, ek))
    return 0;
  edge_copy(w->mh, m, 32);
  PAD_H()
  PLAN(JOIN(L(kem), _encaps))
  edge_copy(key, w->g, 32);
  WIPE_WORK(offsetof(L(work), e))
  return 1;
}

void F(encaps_prepared)(uint8_t *c, uint8_t *key, const JOIN(JOIN(fastpq_mlkem, N), _ek) * p, const uint8_t *m) {
  const L(public) *made = (const L(public) *)p;
  pool P[1];
  L(work) w[1];
  edge_copy(w->mh, m, 32);
  memcpy(w->mh + 32, made->h, 32);
  PLAN(JOIN(L(kem), _encaps_prepared))
  edge_copy(key, w->g, 32);
  WIPE_WORK(offsetof(L(work), e))
}

/* Algorithms 15 and 18. */
INLINE void L(begin)(L(work) * w, const uint8_t *ct, const uint8_t *h, const uint8_t *z, uint8_t *last_j) {
  memcpy(w->mh + 32, h, 32);
  edge_copy(w->first, z, 32);
  memcpy(w->first + 32, ct, 104);
  pad(last_j, ct + CT, 32 + CT, 0x1f);
}

#define EXPAND(i) JOIN(kem_expand_prepare, DU)(&w->y[i], ct + 32 * DU * (i), w->tmp);
#define DECRYPT() L(kem_decrypt)(w->mh, s, w->y, ct + 32 * DU * K, w->tmp);
#define DECRYPT_WITH(...) CALL_WITH(kem_decrypt, w->mh, s, w->y, ct + 32 * DU * K, w->tmp, RIDER(__VA_ARGS__));

#undef TAKE_H
#define TAKE_H(slot, at) memcpy(made->h, OUT(slot, at), 32);
int F(decaps)(uint8_t *key, const uint8_t *ct, const uint8_t *dk) {
  pool P[1];
  L(work) w[1];
  L(public) made[1];
  const uint8_t *ek = dk + 384 * K;
  const kem_poly *s = w->e;
  uint8_t last[136], last_j[136], *c = w->c;
  L(begin)(w, ct, ek + EK, ek + EK + 32, last_j);
  PAD_H()
  L(decode)(w->e, dk);
  L(decode)(made->t, ek);
  PLAN(JOIN(L(kem), _decaps))
  int whole = 0;
  if (!memcmp(made->h, ek + EK, 32)) {
    L(kem_select)(key, w->g, w->reject, ct, c);
    whole = 1;
  }
  WIPE_WORK(sizeof *w)
  return whole;
}

void F(decaps_prepared)(uint8_t *key, const uint8_t *ct, const JOIN(JOIN(fastpq_mlkem, N), _dk) * p) {
  const L(private) *kept = (const L(private) *)p;
  const L(public) *made = &kept->pub;
  pool P[1];
  L(work) w[1];
  uint8_t last_j[136], *c = w->c;
  L(begin)(w, ct, made->h, kept->z, last_j);
#ifdef KEM_KEY_FACTOR
#undef EXPAND
#undef DECRYPT
#define EXPAND(i) JOIN(kem_expand_ntt, DU)(&w->e[i], ct + 32 * DU * (i), w->tmp);
#define DECRYPT() L(kem_decrypt)(w->mh, w->e, kept->s, ct + 32 * DU * K, w->tmp);
#else
  const kem_poly *s = kept->s;
#endif
  PLAN(JOIN(L(kem), _decaps_prepared))
  L(kem_select)(key, w->g, w->reject, ct, c);
  WIPE_WORK(sizeof *w)
}

#undef N
#undef K
#undef ETA
#undef DU
#undef DV
#undef EK
#undef CT
#undef F
#undef L
#undef ENTRIES
#undef SIGMA
#undef H
#undef J
#undef TAKE_J
#undef WIPE_WORK
#undef D
#undef RHO
#undef TAKE_G
#undef TAKE_H
#undef SECRET
#undef ERROR
#undef KEY_ROW
#undef PAD_H
#undef M
#undef FACTOR
#undef ROW_U
#undef ROW_V
#undef CALL_WITH
#undef ROW_U_WITH
#undef ROW_V_WITH
#undef EXPAND
#undef DECRYPT
#undef DECRYPT_WITH
