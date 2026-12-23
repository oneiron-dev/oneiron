/* The top-level operations, compiled once for each target. */
FUNCTIONS(DECLARE)
#include "pool.h"
#include "sha3.inc"
/* The buffer of a sampler at its first call. The portable samplers write only the entries that they reach. */
#ifdef kem_sample
#define FRESH(p, bytes) p
#else
#define ROUTINES_IN_C
#define FRESH(p, bytes) (memset(p, 0, bytes), p)
#endif
#include "kem.h"
#define N 512
#define K 2
#define ETA 3
#define DU 10
#define DV 4
#include "mlkem.inc"
#define N 768
#define K 3
#define ETA 2
#define DU 10
#define DV 4
#include "mlkem.inc"
#define N 1024
#define K 4
#define ETA 2
#define DU 11
#define DV 5
#include "mlkem.inc"
#include "dsa.h"
#define N 44
#define K 4
#define L 4
#define ETA 2
#define TAU 39
#define OMEGA 80
#define LOG_GAMMA1 17
#define TILDE 32
#include "mldsa.inc"
#define N 65
#define K 6
#define L 5
#define ETA 4
#define TAU 49
#define OMEGA 55
#define LOG_GAMMA1 19
#define TILDE 48
#include "mldsa.inc"
#define N 87
#define K 8
#define L 7
#define ETA 2
#define TAU 60
#define OMEGA 75
#define LOG_GAMMA1 19
#define TILDE 64
#include "mldsa.inc"
#ifdef FASTPQ_ALL_WIDTHS
#include "table.inc"
#endif
