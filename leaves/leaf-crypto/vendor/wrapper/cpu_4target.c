/* Four-target CPU detection for the vendored fastpq provider.
 * Routes ONLY AMD Zen 4+ to FASTPQ_ZEN, x86_64 AVX2 without AVX-512 to FASTPQ_AVX2,
 * Apple Silicon arm64 with SHA-3 to FASTPQ_APPLE, and every other processor (including
 * Intel AVX-512, non-AVX2 x86_64, non-Apple ARM, and ARM without SHA-3) to FASTPQ_PORTABLE. */
#if defined(__APPLE__) && !defined(_DARWIN_C_SOURCE)
#define _DARWIN_C_SOURCE
#endif
#include "edge.h"
#include "fastpq.h"

#if defined(FASTPQ_ARM) && defined(__linux__)
#include <sys/auxv.h>
static unsigned arm_linux_flags(unsigned long hw) {
  return (unsigned)(((hw >> 24) & 1UL) * FASTPQ_DIT | ((hw >> 29) & 1UL) * FASTPQ_SB);
}
static int arm_linux_is_apple_sha3(unsigned long hw) {
  if (!((hw >> 17) & 1UL) || !((hw >> 11) & 1UL))
    return 0;
  unsigned long midr = 0;
  __asm__ volatile("mrs %0, midr_el1" : "=r"(midr));
  return ((midr >> 24) & 255UL) == 0x61UL;
}
unsigned fastpq_cpu(void) {
  unsigned long hw = getauxval(AT_HWCAP);
  unsigned target = arm_linux_is_apple_sha3(hw) ? FASTPQ_APPLE : FASTPQ_PORTABLE;
  return target | arm_linux_flags(hw);
}
int fastpq_target_supported(unsigned target) {
  unsigned t = target & 255u;
  if (t == FASTPQ_PORTABLE)
    return 1;
  if (t == FASTPQ_APPLE)
    return arm_linux_is_apple_sha3(getauxval(AT_HWCAP));
  return 0;
}
#elif defined(FASTPQ_ARM) && defined(__APPLE__)
#include <sys/sysctl.h>
static unsigned has(const char *name) {
  int v = 0;
  size_t n = sizeof v;
  return sysctlbyname(name, &v, &n, 0, 0) == 0 && v == 1;
}
unsigned fastpq_cpu(void) {
  return (has("hw.optional.armv8_2_sha3") ? FASTPQ_APPLE : FASTPQ_PORTABLE) |
         has("hw.optional.arm.FEAT_DIT") * FASTPQ_DIT |
         has("hw.optional.arm.FEAT_SB") * FASTPQ_SB;
}
int fastpq_target_supported(unsigned target) {
  unsigned t = target & 255u;
  if (t == FASTPQ_PORTABLE)
    return 1;
  if (t == FASTPQ_APPLE)
    return (int)has("hw.optional.armv8_2_sha3");
  return 0;
}
#elif defined(FASTPQ_ARM)
unsigned fastpq_cpu(void) { return FASTPQ_PORTABLE; }
int fastpq_target_supported(unsigned target) { return (target & 255u) == FASTPQ_PORTABLE; }
#elif defined(FASTPQ_X86)
#include <cpuid.h>
static void x86_probe(int *has_avx2, int *has_avx512, int *has_zen) {
  const unsigned avx2 = bit_AVX2 | bit_BMI | bit_BMI2;
  const unsigned vbmi = bit_AVX512VBMI | bit_AVX512VBMI2 | bit_AVX512VNNI;
  const unsigned avx512 = bit_AVX512F | bit_AVX512DQ | bit_AVX512BW | bit_AVX512VL;
  unsigned a, b, c, d, high, xcr0;
  *has_avx2 = 0;
  *has_avx512 = 0;
  *has_zen = 0;
  if (!__get_cpuid(1, &a, &b, &c, &d) || (~c & (bit_OSXSAVE | bit_AVX | bit_POPCNT)))
    return;
  if (!__get_cpuid_count(7, 0, &a, &b, &c, &d))
    return;
  __asm__ volatile("xgetbv" : "=a"(xcr0), "=d"(high) : "c"(0));
  if ((xcr0 & 6u) != 6u || (~b & avx2))
    return;
  *has_avx2 = 1;
  if ((xcr0 & 0xe6u) != 0xe6u || (~b & avx512))
    return;
  *has_avx512 = 1;
  if (~c & vbmi)
    return;
  __cpuid(0, a, b, c, d);
  if (b == signature_AMD_ebx)
    *has_zen = 1;
}
unsigned fastpq_cpu(void) {
  int has_avx2, has_avx512, has_zen;
  x86_probe(&has_avx2, &has_avx512, &has_zen);
  if (has_zen)
    return FASTPQ_ZEN;
  if (has_avx2 && !has_avx512)
    return FASTPQ_AVX2;
  return FASTPQ_PORTABLE;
}
int fastpq_target_supported(unsigned target) {
  unsigned t = target & 255u;
  if (t == FASTPQ_PORTABLE)
    return 1;
  int has_avx2, has_avx512, has_zen;
  x86_probe(&has_avx2, &has_avx512, &has_zen);
  if (t == FASTPQ_AVX2)
    return has_avx2;
  if (t == FASTPQ_ZEN)
    return has_zen;
  return 0;
}
#else
unsigned fastpq_cpu(void) { return FASTPQ_PORTABLE; }
int fastpq_target_supported(unsigned target) { return (target & 255u) == FASTPQ_PORTABLE; }
#endif
