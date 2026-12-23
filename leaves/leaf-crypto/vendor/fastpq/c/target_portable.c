/* Portable C. */
#include "machine.h"
#include "api.h"
#define TARGET portable
#define POOL_W 1
#define edge_wipe fastpq_edge_wipe_portable
#define edge_copy memmove
#include "target.inc"
