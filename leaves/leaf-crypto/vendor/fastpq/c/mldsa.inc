/* ML-DSA for one parameter set: N is 44, 65 or 87, and the other names are those of FIPS 204, table 1; TILDE is the length
 * of the commitment hash. Key generation, verification and the start of signing follow plans (plans_dsa.h). */
#define PK_BYTES (32 + 320 * K)
#define S_BYTES (ETA == 2 ? 96 : 128)
#define Z_BYTES (32 * (LOG_GAMMA1 + 1))
#define W1_BYTES (N == 44 ? 192 : 128)
#define T0_AT (128 + S_BYTES * (L + K))
#define HINT_AT (TILDE + Z_BYTES * L)
#define BLOCKS ((64 + W1_BYTES * K) / 136 + 1) /* of mu || w1 */
#define F(name) T(JOIN(JOIN(mldsa, N), JOIN(_, name)))
#define S(name) JOIN(name, N)
#define RING(name) DSA(RING, name)
#define RING_N(name) RING(S(name))
#define DSA_PLAN(name) PLAN(JOIN(S(dsa), name))

typedef struct {
  dsa_poly a[L];
  uint8_t spare[64];
} S(row);
typedef struct {
  uint8_t cpu[32], key[32], tr[64];
  S(row) a[K];
  dsa_window s[L + K];
  dsa_tail t0[K];
} S(signer);
typedef struct {
  uint8_t cpu[64], tr[64];
  S(row) a[K];
  dsa_tail t1[K];
} S(verifier);
#define SIGNER JOIN(S(fastpq_mldsa), _signer)
#define VERIFIER JOIN(S(fastpq_mldsa), _verifier)
_Static_assert(sizeof(S(signer)) <= sizeof(SIGNER) && sizeof(S(verifier)) <= sizeof(VERIFIER), "");

/* All rows of the matrix are kept, or three at a time. whole becomes 0 if a sampler runs out of bytes. */
#define ROW(i) rows[kept ? (i) : (i) % 3]
#define BLOCK(slot, b) OUT(slot, 168 * ((b) % 5))
#define ENTRIES(n, count, slot, at) whole &= S(entries)(rows, kept, n, count, P, slot, at);
static NOINLINE int S(entries)(S(row) * rows, int kept, size_t n, size_t count, const pool *P, size_t slot, size_t at) {
  int whole = 1;
  for (size_t end = n + count; n < end; n++, slot++)
    whole &= entry(ROW(n / L).a[n % L].c, P, slot, at);
  return whole;
}
#define PK(b) ((b) < PK_BYTES / 136 ? pk + 136 * (b) : last)
#define TAKE_TR(slot, at) memcpy(tr, BLOCK(slot, at), 64);
#define PAD_PK() pad(last, pk + PK_BYTES, PK_BYTES, 0x1f);

/* Algorithm 6. Each row of t1 is written to pk as soon as its inputs are available, so that the hash of pk can start. */
typedef struct {
  dsa_hat s1[L];
  _Alignas(64) int8_t s[K + 1][320]; /* s2, then one entry of s1 */
  _Alignas(64) uint8_t scratch[DSA_SCRATCH], seeds[128];
} S(making);
#define XI seed
#define RHO w->seeds
#define SIGMA (w->seeds + 32)
#define TAKE_SEEDS(slot, at)                                      \
  edge_copy(w->seeds, BLOCK(slot, at), 128), MADE_PUBLIC(w->seeds, 32); \
  memcpy(pk, w->seeds, 32), memcpy(sk, w->seeds, 32), edge_copy(sk + 32, w->seeds + 96, 32);
#define SMALL(n, slot, at) whole &= S(small)(w, sk, n, P, slot, BLOCK(slot, at), BLOCK(slot, at + 1));
#define KEY_ROW(i)                                                                                               \
  RING_N(key_row)(pk + 32 + 320 * (i), sk + T0_AT + 416 * (i), ROW(i).a, w->s1, w->s[i], w->scratch);  \
  MADE_PUBLIC(pk + 32 + 320 * (i), 320);

/* Entry n of s1, s2, from up to four blocks, rarely more than two: FIPS 204, appendix C, allows a limit of 481 bytes or more. */
static int S(small)(S(making) * w, uint8_t *sk, size_t n, const pool *P, int slot, const uint8_t *first, const uint8_t *second) {
  int8_t *s = w->s[n < L ? K : n - L];
  size_t count = DSA(ETA, JOIN(eta, ETA))(FRESH(s, 256), first, 0);
  MADE_PUBLIC(&count, sizeof count);
  if (count < 256) {
    count = DSA(ETA, JOIN(eta, ETA))(s, second, count);
    MADE_PUBLIC(&count, sizeof count);
  }
  if (count < 256) {
    further more;
    slot_out(more.s, SLOTS, slot);
    for (int b = 2; b < 4 && count < 256; b++) {
      count = DSA(ETA, JOIN(eta, ETA))(s, next_block(&more), count);
      MADE_PUBLIC(&count, sizeof count);
    }
    edge_wipe(&more, sizeof more);
  }
  DSA(ETA, JOIN(pack_eta, ETA))(sk + 128 + S_BYTES * n, s);
  if (n < L)
    RING(ntt_small)(&w->s1[n], s, w->scratch);
  return count == 256;
}

static NOINLINE int S(generate)(uint8_t *pk, uint8_t *sk, const uint8_t *seed, S(row) * rows, int kept) {
  pool P[1];
  S(making) w[1];
  uint8_t last[136], *tr = sk + 64;
  int whole = 1;
  DSA_PLAN(_keygen)
  edge_wipe(SLOTS, 256 * POOL_W);
  edge_wipe(w, sizeof *w);
  if (!whole)
    forget(sk, T0_AT + 416 * K);
  return whole;
}

int F(keygen)(uint8_t *pk, uint8_t *sk, const uint8_t *seed) {
  S(row) rows[3];
  return S(generate)(pk, sk, seed, rows, 0);
}

/* The windows of s1 and s2; returns whether all entries are in range. */
static int S(open)(dsa_window *s, const uint8_t *sk, void *scratch) {
  size_t bad = 0;
  for (int n = 0; n < L + K; n++) {
    size_t verdict = RING(JOIN(windows, ETA))(&s[n], sk + 128 + S_BYTES * n, scratch);
    MADE_PUBLIC(&verdict, sizeof verdict);
    bad |= verdict;
  }
  return !bad;
}

static int S(keep)(S(signer) * key, const uint8_t *sk) {
  _Alignas(64) uint8_t scratch[DSA_SCRATCH];
  int whole = S(open)(key->s, sk, scratch);
  for (int i = 0; i < K; i++)
    RING(prepare_t0)(&key->t0[i], sk + T0_AT + 416 * i, scratch);
  edge_copy(key->key, sk + 32, 32);
  memcpy(key->tr, sk + 64, 64);
  edge_wipe(scratch, sizeof scratch);
  return whole;
}

int F(keygen_prepared)(uint8_t *pk, SIGNER *p, const uint8_t *seed) {
  _Alignas(64) uint8_t sk[(T0_AT + 416 * K + 63) / 64 * 64];
  int whole = S(generate)(pk, sk, seed, ((S(signer) *)p)->a, 1) && S(keep)((S(signer) *)p, sk);
  edge_wipe(sk, sizeof sk);
  return whole;
}

#undef RHO
#define RHO rho
static NOINLINE int S(expand)(S(row) * rows, const uint8_t *rho) {
  pool P[1];
  int whole = 1, kept = 1;
  DSA_PLAN(_matrix)
  return whole;
}

int F(prepare_sk)(SIGNER *p, const uint8_t *sk) {
  int whole = S(expand)(((S(signer) *)p)->a, sk);
  return whole & S(keep)((S(signer) *)p, sk);
}

/* Algorithm 7. The masks for later attempts are generated alongside other work, in one of two ways, into a ring buffer of
 * areas. With DSA_CARRY an area has spare slots for a call that is wider than the masks left. Otherwise ride starts RIDERS masks
 * while fewer than 2 L + DSA_AHEAD are started, and fill up to POOL_W while fewer than L are: LIVE is the most that can be
 * started and not yet used. An area holds at least RIDERS masks, and the oldest may have one left. AREAS also counts area 0 and
 * those that a call of full width skips at the end of the ring. */
#ifdef DSA_CARRY
#define AREA ((L + 2) * STRIDE)
#define AREAS 2
#define LIVE L
#else
#define RIDERS (DSA_RIDE - 1)
#define AREA (DSA_RIDE * STRIDE)
#define AREAS (RIDERS ? (LIVE + RIDERS - 2) / (RIDERS + !RIDERS) + POOL_W / DSA_RIDE + 1 : L + 1)
#define LIVE (L + DSA_AHEAD + RIDERS > POOL_W ? 2 * L + DSA_AHEAD + RIDERS - 1 : L + POOL_W - 1)
#endif
typedef struct {
  _Alignas(64) uint8_t ring[AREAS][AREA];
  _Alignas(64) uint64_t s[32 * POOL_W];
  dsa_hat y[L];
  dsa_low low[K];
  dsa_tail t0; /* one entry, if the key is not prepared */
#ifdef DSA_CARRY
  _Alignas(64) uint64_t lone[32];
  _Alignas(64) uint8_t unread[192];
#endif
  _Alignas(64) uint8_t scratch[DSA_SCRATCH], z[L * Z_BYTES + 64], commitment[136 * BLOCKS + 64], keyed[136], sigma[64], hints[K][32];
  dsa_tail c;
  dsa_aimed aimed;
  uint8_t ball[136];
  uint16_t offsets[64];
  const uint8_t *mask[LIVE + L]; /* mask kappa + n is at mask[n] */
  size_t kappa, begun, made;     /* the first mask of this attempt; masks started and completed, counted from it */
  size_t ones;                   /* the hints so far; a variable could be left on the stack */
  size_t blocks;                 /* blocks done of the masks in progress */
  size_t area, used;             /* the next area, and one past the last area used */
  uint8_t *out;                  /* the area of the masks in progress */
} S(signing);

#ifdef DSA_CARRY
_Static_assert(136 * (K - 1) <= 64 + W1_BYTES * (K - 1), ""); /* block i - 1 is complete before row i */
/* Each row but the first carries a block of the commitment hash, in slot 0, which is a lone state. The first five NTTs (for L = 4,
 * four and the first row) carry the first mask of the next attempt, and the pool generates the others. Two areas alternate. */
_Static_assert(POOL_WORD(24, 0) == 24, "");
INLINE void S(place)(S(signing) * w, size_t first, size_t width) {
  (void)first, (void)width;
  w->area ^= 1, w->used = 2;
  w->out = w->ring[w->area];
  for (size_t j = 0; j < L; j++, w->begun++)
    w->mask[w->begun] = w->out + j * STRIDE;
}

static void S(fill)(S(signing) * w) {
  if (w->begun == 0)
    S(place)(w, 0, L);
  for (size_t n = w->made, width; n < L; n += width) {
    _Alignas(64) uint64_t tail[POOL_W];
    for (size_t j = 0; j < POOL_W; j++)
      tail[j] = (w->kappa + n + j) | 0x1f << 16;
    keccak_seed8_136(w->s, (1 << POOL_W) - 1, w->sigma, tail);
    width = L - n == 1 ? 1 : L - n < 4 || L - n == 6 ? 3 : POOL_W; /* six as two calls of three */
    if (width == 1)
      keccak_run1(w->s, w->out + n * STRIDE, zeros, zeros, 5, 136);
    else if (width == 3)
      keccak_run3(w->s, w->out + n * STRIDE, zeros, zeros, 5, 136);
    else
      JOIN(keccak_run, POOL_W)(w->s, w->out + n * STRIDE, zeros, zeros, 5, 136);
  }
}

/* Computes w1 and its hash, in ball, and returns a block of bytes for the challenge. */
INLINE const uint8_t *S(commit)(S(signing) * w, const S(row) * a) {
  dsa_job job;
  S(fill)(w);
  S(place)(w, 0, L);
  w->made = L + 1; /* counts the carried mask */
  for (size_t i = 0; i < 25; i++)
    w->lone[i] = i < 8 ? word_from(w->sigma + 8 * i) : i == 8 ? (w->kappa + L) | 0x1f << 16 : (uint64_t)(i == 16) << 63;
  keccak_clear(w->s, 1);
  for (size_t j = 0; j < L; j++) {
    job.s = w->lone, job.in = zeros, job.out = w->out + 136 * j;
    if (j < 5)
      WITH(JOIN(mask_ntt, LOG_GAMMA1), &job, &w->y[j], w->mask[j], w->scratch);
    else
      RING(JOIN(mask_ntt, LOG_GAMMA1))(&w->y[j], w->mask[j], w->scratch);
  }
  for (size_t i = 0; i < K; i++) {
    if (i)
      job.s = w->s, job.in = w->commitment + 136 * (i - 1), job.out = w->unread;
    else
      job.s = w->lone, job.in = zeros, job.out = w->out + 136 * 4;
    if (i || L < 5)
      WITH(S(commit_row), &job, w->commitment + 64 + W1_BYTES * i, &w->low[i], a[i].a, w->y, w->scratch);
    else
      RING_N(commit_row)(w->commitment + 64, &w->low[0], a[0].a, w->y, w->scratch);
  }
  end_at(w->commitment, 64 + W1_BYTES * K);
  keccak_chain1(w->s, w->unread, w->commitment + 136 * (K - 1), BLOCKS - (K - 1));
  edge_copy(w->ball, w->unread, TILDE);
  MADE_PUBLIC(w->ball, TILDE);
  keccak_clear(w->s, 1);
  keccak_run1(w->s, w->unread, w->ball, zeros, 1, 136);
  return w->unread;
}
#else
/* While the commitment is hashed in slot 0, the other slots of the calls generate masks, RIDERS at a time, and their bytes stay
 * where the calls write them. An area is in use until the attempt that takes its last mask has ended, and at most LIVE masks
 * are started and not yet used. Area 0 takes the output of calls without masks. */

/* Assigns memory to the masks in slots first to width - 1. */
INLINE void S(place)(S(signing) * w, size_t first, size_t width) {
  size_t areas = (width + DSA_RIDE - 1) / DSA_RIDE;
  if (w->area + areas > AREAS)
    w->area = 1;
  w->out = (uint8_t *)w->ring + w->area * sizeof w->ring[0];
  w->area += areas;
  w->used = w->area > w->used ? w->area : w->used;
  for (size_t j = first; j < width; j++, w->begun++)
    w->mask[w->begun] = w->out + j * STRIDE;
}

INLINE void S(begin)(S(signing) * w, size_t first, size_t width) {
  _Alignas(64) uint64_t tail[POOL_W];
  for (size_t j = 0; j < POOL_W; j++) /* below first the difference wraps; those slots are not seeded */
    tail[j] = ((w->kappa + w->begun + j - first) & 0xffff) | 0x1f << 16;
  keccak_seed8_136(w->s, ((size_t)1 << width) - ((size_t)1 << first), w->sigma, tail);
  S(place)(w, first, width);
}

/* Completes the first wanted masks, using all slots. */
static void S(fill)(S(signing) * w, size_t wanted) {
  if (w->made < wanted && w->blocks < 5) {
    JOIN(keccak_run, DSA_RIDE)(w->s, w->out + 136 * w->blocks, zeros, zeros, 5 - w->blocks, 136);
    w->made = w->begun, w->blocks = 5;
  }
  for (; w->made < wanted; w->made = w->begun)
    if (wanted - w->made > DSA_RIDE) {
      S(begin)(w, 0, POOL_W);
      JOIN(keccak_run, POOL_W)(w->s, w->out, zeros, zeros, 5, 136);
    } else {
      S(begin)(w, 0, DSA_RIDE);
      JOIN(keccak_run, DSA_RIDE)(w->s, w->out, zeros, zeros, 5, 136);
    }
}

/* Absorbs count blocks in slot 0 and generates the first wanted masks in the other slots. Returns 64 bytes of output, or 136 if count is 1. */
static const uint8_t *S(ride)(S(signing) * w, const uint8_t *in, size_t count, size_t wanted) {
  for (;;) {
    if (w->blocks == 5) {
      if (!RIDERS || w->begun >= wanted) {
        if (count == 1)
          JOIN(keccak_run, DSA_LONE)(w->s, w->ring[0], in, zeros, 1, 136);
        else
          keccak_chain1(w->s, w->ring[0], in, count);
        return w->ring[0];
      }
      S(begin)(w, 1, DSA_RIDE);
      w->blocks = 0;
    }
    size_t n = count < 5 - w->blocks ? count : 5 - w->blocks;
    JOIN(keccak_run, DSA_RIDE)(w->s, w->out + 136 * w->blocks, in, zeros, n, 136);
    in += 136 * n, count -= n, w->blocks += n;
    if (w->blocks == 5)
      w->made = w->begun;
    if (count == 0)
      return w->out + 136 * (w->blocks - 1);
  }
}

INLINE const uint8_t *S(commit)(S(signing) * w, const S(row) * a) {
  S(fill)(w, L);
  for (size_t j = 0; j < L; j++)
    RING(JOIN(mask_ntt, LOG_GAMMA1))(&w->y[j], w->mask[j], w->scratch);
  for (size_t i = 0; i < K; i++)
    RING_N(commit_row)(w->commitment + 64 + W1_BYTES * i, &w->low[i], a[i].a, w->y, w->scratch);
  end_at(w->commitment, 64 + W1_BYTES * K);
  keccak_clear(w->s, 1);
  edge_copy(w->ball, S(ride)(w, w->commitment, BLOCKS, 2 * L + DSA_AHEAD), TILDE);
  MADE_PUBLIC(w->ball, TILDE);
  keccak_clear(w->s, 1);
  return S(ride)(w, w->ball, 1, 2 * L + DSA_AHEAD);
}
#endif

/* One attempt: 1 if it is accepted, 0 if not, -1 if SampleInBall ran out of bytes. The polynomials are checked one at a time,
 * up to the first that fails. z comes first, so that every outcome can be simulated from t (writeup/signing-time.md).
 * t0 is prepared, or read from packed. */
static int S(attempt)(S(signing) * w, const S(row) * a, const dsa_window *s, const dsa_tail *t0, const uint8_t *packed) {
  size_t verdict;
  const uint8_t *bytes = S(commit)(w, a);
  MADE_PUBLIC(bytes, 136);
  if (!challenge(w->offsets, bytes, w->s, 0, TAU))
    return -1;
  RING_N(aim)(&w->aimed, w->offsets, s);
  for (size_t j = 0; j < L; j++) {
    verdict = RING_N(z_)(w->z + Z_BYTES * j, w->mask[j], &w->aimed, j * sizeof *s, w->scratch);
    MADE_PUBLIC(&verdict, sizeof verdict);
    if (verdict)
      return 0;
  }
  for (size_t i = 0; i < K; i++) {
    verdict = RING_N(r0_)(&w->low[i], &w->aimed, (L + i) * sizeof *s, w->scratch);
    MADE_PUBLIC(&verdict, sizeof verdict);
    if (verdict)
      return 0;
  }
  RING_N(hint_c)(&w->c, w->offsets, t0, w->scratch);
  w->ones = 0;
  for (size_t i = 0; i < K; i++) {
    if (packed)
      RING(prepare_t0)(&w->t0, packed + 416 * i, w->scratch);
    verdict = RING_N(hint)(w->hints[i], &w->low[i], w->commitment + 64 + W1_BYTES * i, packed ? 0 : i * sizeof *t0, &w->c, w->scratch);
    PUBLIC_IF_ACCEPTED(&verdict, sizeof verdict);
    w->ones += verdict;
  }
  if (PUBLIC_OUTCOME(verdict, OMEGA < w->ones))
    return 0;
  return 1;
}

INLINE void S(start)(S(signing) * w, const uint8_t *key, const uint8_t *rnd) {
  w->kappa = 0, w->begun = 0, w->made = 0, w->blocks = 5, w->area = 1, w->used = 1;
  edge_copy(w->keyed, key, 32);
  edge_copy(w->keyed + 32, rnd, 32);
  end_at(w->keyed, 128);
  end_at(w->ball, TILDE);
}

/* At most 1024 attempts, above the minimum limit of FIPS 204, appendix C. */
static int S(finish)(uint8_t *sig, S(signing) * w, int whole, const S(row) * a, const dsa_window *s, const dsa_tail *t0, const uint8_t *packed) {
  int accepted = 0;
  if (whole)
    for (size_t n = 0; n < 1024; n++) {
      accepted = S(attempt)(w, a, s, t0, packed);
      if (accepted)
        break;
      w->kappa += L, w->begun -= L, w->made -= L;
      for (size_t i = 0; i < w->begun; i++)
        w->mask[i] = w->mask[i + L];
    }
  if (accepted == 1) {
    MADE_PUBLIC(w->z, L * Z_BYTES);
    MADE_PUBLIC(w->hints, sizeof w->hints);
    memcpy(sig, w->ball, TILDE);
    memcpy(sig + TILDE, w->z, L * Z_BYTES);
    pack_hints(sig + HINT_AT, (const uint8_t *)w->hints, K, OMEGA);
  }
  edge_wipe(w->ring, w->used * sizeof w->ring[0]);
#ifndef ROUTINES_IN_C
  edge_wipe(w->s, sizeof *w - offsetof(S(signing), s));
#else /* memset may not run past the end of a member; the stack is cleared after the call */
#define ERASE(member) edge_wipe(&w->member, sizeof w->member)
  ERASE(s), ERASE(y), ERASE(low), ERASE(t0), ERASE(scratch), ERASE(z), ERASE(commitment), ERASE(keyed), ERASE(sigma), ERASE(hints);
#undef ERASE
#endif
  return accepted == 1;
}

#undef SIGMA
#define SIGMA w->sigma
/* If mu is given, the message is empty and its hash is not used. */
#define MESSAGE (message_state(state, tr, 0, context, context_length, text, length), state)
#define KEYED(b) w->keyed
#define TAKE_MU(slot, at) memcpy(w->keyed + 64, mu ? mu : BLOCK(slot, at), 64);
#define TAKE_SIGMA(slot, at) edge_copy(w->sigma, BLOCK(slot, at), 64), S(place)(w, 0, L), w->made = L;
#define MASK(n, slot, at) join_blocks(w->out + (n) * STRIDE, OUT(slot, 0), at);
static NOINLINE int S(sign)(uint8_t *sig, const uint8_t *sk, const uint8_t *text, size_t length, const uint8_t *context,
                            size_t context_length, const uint8_t *mu, const uint8_t *rnd) {
  dsa_window s[L + K];
  S(row) rows[K];
  S(signing) w[1];
  int kept = 1, whole = S(open)(s, sk, w->scratch);
  S(start)(w, sk + 32, rnd);
  {
    pool P[1];
    uint64_t state[25];
    const uint8_t *rho = sk, *tr = sk + 64;
    DSA_PLAN(_sign)
    edge_wipe(SLOTS, 256 * POOL_W);
  }
  memcpy(w->commitment, w->keyed + 64, 64);
  whole = S(finish)(sig, w, whole, rows, s, &w->t0, sk + T0_AT);
  edge_wipe(s, sizeof s);
  return whole;
}

int F(sign)(uint8_t *sig, const uint8_t *sk, const uint8_t *text, size_t length, const uint8_t *context, size_t context_length, const uint8_t *rnd) {
  return context_length < 256 && S(sign)(sig, sk, text, length, context, context_length, 0, rnd);
}

int F(sign_mu)(uint8_t *sig, const uint8_t *sk, const uint8_t *mu, const uint8_t *rnd) { return S(sign)(sig, sk, 0, 0, 0, 0, mu, rnd); }

int F(sign_prepared_mu)(uint8_t *sig, const SIGNER *p, const uint8_t *mu, const uint8_t *rnd) {
  const S(signer) *key = (const S(signer) *)p;
  S(signing) w[1];
  S(start)(w, key->key, rnd);
  memcpy(w->keyed + 64, mu, 64);
  memcpy(w->commitment, mu, 64);
  keccak_clear(w->s, 1);
  keccak_chain1(w->s, w->ring[0], w->keyed, 1);
  edge_copy(w->sigma, w->ring[0], 64);
  return S(finish)(sig, w, 1, key->a, key->s, key->t0, 0);
}

int F(sign_prepared)(uint8_t *sig, const SIGNER *p, const uint8_t *text, size_t length, const uint8_t *context, size_t context_length,
                     const uint8_t *rnd) {
  uint8_t mu[64];
  return T(mldsa_mu)(mu, ((const S(signer) *)p)->tr, 0, context, context_length, text, length) && F(sign_prepared_mu)(sig, p, mu, rnd);
}

/* Algorithm 8. The hash of pk, then mu, then the commitment hash are computed alongside the matrix. */
typedef struct {
  dsa_hat z[L];
  dsa_tail c, t1;
  _Alignas(64) uint8_t scratch[DSA_SCRATCH], commitment[136 * BLOCKS + 64], hints[K][32];
  _Alignas(64) int8_t terms[256];
  uint64_t ball[25];
  uint16_t offsets[64];
} S(verifying);

/* Reads the hints and z; returns whether they are well formed. */
static int S(read)(S(verifying) * w, const uint8_t *sig) {
  size_t large = 0;
  if (!unpack_hints((uint8_t *)w->hints, sig + HINT_AT, K, OMEGA))
    return 0;
  for (int j = 0; j < L; j++)
    large |= RING_N(z_ntt)(&w->z[j], sig + TILDE + Z_BYTES * j, w->scratch);
  short_state(w->ball, sig, TILDE);
  return !large;
}

static NOINLINE void S(row_of_w1)(S(verifying) * w, size_t i, const dsa_poly *a, const uint8_t *t1) {
  uint8_t *w1 = w->commitment + 64 + W1_BYTES * i;
  if (t1)
    RING(prepare_t1)(&w->t1, t1 + 320 * i, w->scratch);
  memcpy(w1, w->hints[i], 32);
  RING_N(verify_row)(w1, a, w->z, t1 ? 0 : i * sizeof w->t1, &w->c, w->scratch);
  if (i == K - 1)
    end_at(w->commitment, 64 + W1_BYTES * K);
}

#undef RHO
#undef TAKE_MU
#define RHO pk
#define BALL w->ball
#define COMMITMENT(b) (w->commitment + 136 * (b))
#define TAKE_MU(slot, at) memcpy(w->commitment, mu ? mu : BLOCK(slot, at), 64);
#define TAKE_C(slot, at)                                         \
  if (!challenge(w->offsets, BLOCK(slot, at), SLOTS, slot, TAU))    \
    return 0;                                                    \
  spread(w->terms, w->offsets, TAU);                             \
  RING_N(verify_c)(&w->c, w->offsets, t1, w->scratch, w->terms);
#define VERIFY_ROW(i) S(row_of_w1)(w, i, ROW(i).a, packed);
#define TAKE_TILDE(slot, at) whole = whole && !memcmp(BLOCK(slot, at), sig, TILDE);

static NOINLINE int S(verify)(const uint8_t *pk, const uint8_t *sig, const uint8_t *text, size_t length, const uint8_t *context,
                            size_t context_length, const uint8_t *mu) {
  pool P[1];
  S(verifying) w[1];
  S(row) rows[3];
  const dsa_tail *t1 = &w->t1;
  const uint8_t *packed = pk + 32;
  uint64_t state[25];
  uint8_t last[136], tr[64];
  int whole = 1, kept = 0;
  if (!S(read)(w, sig))
    return 0;
  PAD_PK()
  DSA_PLAN(_verify)
  return whole;
}

static NOINLINE int S(verify_kept)(const S(verifier) * key, const uint8_t *sig, const uint8_t *text, size_t length, const uint8_t *context,
                            size_t context_length, const uint8_t *mu) {
  pool P[1];
  S(verifying) w[1];
  const S(row) *rows = key->a;
  const dsa_tail *t1 = key->t1;
  const uint8_t *packed = 0, *tr = key->tr;
  uint64_t state[25];
  int whole = 1, kept = 1;
  if (!S(read)(w, sig))
    return 0;
  DSA_PLAN(_verify_prepared)
  return whole;
}

int F(verify)(const uint8_t *pk, const uint8_t *sig, const uint8_t *text, size_t length, const uint8_t *context, size_t context_length) {
  return context_length < 256 && S(verify)(pk, sig, text, length, context, context_length, 0);
}

int F(verify_mu)(const uint8_t *pk, const uint8_t *sig, const uint8_t *mu) { return S(verify)(pk, sig, 0, 0, 0, 0, mu); }

int F(verify_prepared)(const VERIFIER *p, const uint8_t *sig, const uint8_t *text, size_t length, const uint8_t *context,
                       size_t context_length) {
  return context_length < 256 && S(verify_kept)((const S(verifier) *)p, sig, text, length, context, context_length, 0);
}

int F(verify_prepared_mu)(const VERIFIER *p, const uint8_t *sig, const uint8_t *mu) {
  return S(verify_kept)((const S(verifier) *)p, sig, 0, 0, 0, 0, mu);
}

int F(prepare_pk)(VERIFIER *p, const uint8_t *pk) {
  S(verifier) *key = (S(verifier) *)p;
  _Alignas(64) uint8_t scratch[DSA_SCRATCH];
  _Alignas(64) uint64_t state[25] = {0};
  uint8_t last[136];
  PAD_PK()
  absorb(state, pk, PK_BYTES / 136);
  absorb(state, last, 1);
  bytes_from(key->tr, state, 8);
  for (int i = 0; i < K; i++)
    RING(prepare_t1)(&key->t1[i], pk + 32 + 320 * i, scratch);
  return S(expand)(key->a, pk);
}

#undef N
#undef K
#undef L
#undef ETA
#undef TAU
#undef OMEGA
#undef LOG_GAMMA1
#undef TILDE
#undef PK_BYTES
#undef S_BYTES
#undef Z_BYTES
#undef W1_BYTES
#undef T0_AT
#undef HINT_AT
#undef BLOCKS
#undef F
#undef S
#undef RING
#undef RING_N
#undef DSA_PLAN
#undef SIGNER
#undef VERIFIER
#undef BLOCK
#undef ROW
#undef ENTRIES
#undef PK
#undef TAKE_TR
#undef PAD_PK
#undef XI
#undef RHO
#undef SIGMA
#undef TAKE_SEEDS
#undef SMALL
#undef KEY_ROW
#undef AREA
#undef RIDERS
#undef LIVE
#undef AREAS
#undef MESSAGE
#undef KEYED
#undef TAKE_MU
#undef TAKE_SIGMA
#undef MASK
#undef BALL
#undef COMMITMENT
#undef TAKE_C
#undef VERIFY_ROW
#undef TAKE_TILDE
