/* AArch64 with the SHA-3 instructions on all vector units. */
#include "machine.h"
#include "api.h"
#ifdef FASTPQ_ARM
#define TARGET apple
#define POOL_W 3
#define edge_wipe fastpq_edge_wipe_neon
#define edge_copy fastpq_edge_copy_neon

/* Keccak */
#define KECCAK_NEON apple
#define KECCAK_PAIR_FIRST
#include "keccak_neon.h"

/* ML-KEM */
#include "kem_neon.h"

/* ML-DSA */
#define DSA_SAMPLE neon
#define DSA_ETA neon
#define DSA_CHALLENGE neon
#include "dsa_wide.h"
#define DSA_RING wide
#define DSA_TARGETS DSA_DECLARE(neon) DSA_DECLARE(wide)

#include "target.inc"
#endif
