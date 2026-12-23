/* x86-64 with AVX2 and BMI2. */
#include "machine.h"
#include "api.h"
#ifdef FASTPQ_X86
WITH_AVX2
#define TARGET avx2
#define POOL_W 4
#define edge_wipe fastpq_edge_wipe_avx2
#define edge_copy fastpq_edge_copy_avx2

/* Keccak */
#define KECCAK_SEEDS avx2
#define KECCAK_BOTH 1
#include "keccak_x86.h"

/* ML-KEM */
#include "kem_x86.h"

/* ML-DSA */
#define DSA_SAMPLE avx2
#define DSA_ETA avx2
#define DSA_CHALLENGE avx2
#define DSA_RING avx2
#define DSA_TARGETS DSA_DECLARE(avx2)

#include "target.inc"
END_AVX2
#endif
