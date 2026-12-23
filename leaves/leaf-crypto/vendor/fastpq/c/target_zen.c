/* The target avx512 with Keccak for AMD cores. */
#include "machine.h"
#include "api.h"
#ifdef FASTPQ_X86
WITH_AVX2
#define TARGET zen
#define POOL_W 8
#define edge_wipe fastpq_edge_wipe_avx512
#define edge_copy fastpq_edge_copy_avx2

/* Keccak */
#define KECCAK_SEEDS avx512
#include "keccak_x86.h"

/* ML-KEM */
#define KEM_X86 avx512
#define KEM_WHOLE
#include "kem_x86.h"

/* ML-DSA */
#define DSA_SAMPLE avx512
#define DSA_ETA avx512
#define DSA_CHALLENGE avx512y
#define DSA_RING avx512
#define DSA_TARGETS DSA_DECLARE(avx512) DSA_DECLARE(avx512y)

#include "target.inc"
END_AVX2
#endif
