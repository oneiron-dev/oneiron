#include <string.h>
#include "fastpq.h"

static void init(unsigned cpu, fastpq_sha3 *h, unsigned rate, unsigned domain) {
  memset(h, 0, sizeof *h);
  h->cpu = cpu, h->rate = rate, h->domain = domain;
}
void fastpq_sha3_224_init(unsigned cpu, fastpq_sha3 *h) { init(cpu, h, 144, 0x06); }
void fastpq_sha3_256_init(unsigned cpu, fastpq_sha3 *h) { init(cpu, h, 136, 0x06); }
void fastpq_sha3_384_init(unsigned cpu, fastpq_sha3 *h) { init(cpu, h, 104, 0x06); }
void fastpq_sha3_512_init(unsigned cpu, fastpq_sha3 *h) { init(cpu, h, 72, 0x06); }
void fastpq_shake128_init(unsigned cpu, fastpq_sha3 *h) { init(cpu, h, 168, 0x1f); }
void fastpq_shake256_init(unsigned cpu, fastpq_sha3 *h) { init(cpu, h, 136, 0x1f); }
