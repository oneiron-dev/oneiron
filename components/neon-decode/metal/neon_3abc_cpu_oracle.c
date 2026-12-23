/* SPDX-License-Identifier: Apache-2.0
 * Storage, fixture frontiers and C99 composite reference for the 3abc ABI.
 * Only the contents of mem[] cross the CPU/device boundary. */
#include "bridge_internal.h"
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef char nm_check_is_840_bytes[sizeof(nm_check)==840 ? 1 : -1];

static uint64_t next64(uint64_t *s) {
    uint64_t z = (*s += UINT64_C(0x9e3779b97f4a7c15));
    z = (z ^ (z >> 30)) * UINT64_C(0xbf58476d1ce4e5b9);
    z = (z ^ (z >> 27)) * UINT64_C(0x94d049bb133111eb);
    return z ^ (z >> 31);
}
static void fill(float *x, size_t n, uint64_t *s) {
    for (size_t i=0; i<n; ++i) x[i] = (float)((int)(next64(s)>>48)-32768) * 0x1p-15f;
}
static void quantized(void *dst, size_t n, uint64_t seed, unsigned base) {
    nm_block *w = dst;
    for (size_t i=0; i<n/34; ++i) {
        w[i].d = (uint16_t)(base | (next64(&seed)&1023));
        for (unsigned j=0; j<32; j+=8) {
            uint64_t v = next64(&seed);
            memcpy(w[i].qs+j,&v,8);
        }
    }
}
static void init_cache(nm_ctx *c, unsigned q8) {
    for (int i=K0; i<WEIGHT && c->size[i]; ++i) {
        uint64_t seed = 31337u + (unsigned)i;
        if (q8) quantized(c->mem[i], c->size[i], seed, 0x1c00);
        else {
            uint16_t *p = c->mem[i];
            for (size_t j=0; j<c->size[i]/2; ++j)
                p[j] = nm21_f2h((float)((int)(next64(&seed)>>48)-32768) * 0x1p-15f);
        }
    }
    c->cache_q8=q8;
}
static nm_block *last_row(nm_ctx *c) {
    return (nm_block *)c->mem[WEIGHT] + (c->vocab-1)*(c->d*c->hkv*4/32);
}
int nm_live(void) {
#ifdef NM_LIVE
    return 1;
#else
    return 0;
#endif
}
/* The process-wide startup report (nm_startup_check); written once. */
static nm_check startup;
static int startup_done;
void nm_close(nm_ctx *c) {
    if (!c) return;
    for (int i=0;i<=WEIGHT;++i) free(c->frozen[i]);
#ifdef NM_LIVE
    gpu_close(c);
#else
    for (int i=0; i<NBUFS; ++i) free(c->mem[i]);
#endif
    free(c);
}
/* The startup check opens its own contexts here, never through nm_open, so
 * it cannot recurse into itself. */
static nm_ctx *open_context(uint32_t kind, const char *const *sources) {
    if (kind>NM_LONG_DECODE || sizeof(nm_block)!=34 || sizeof(nm_summary)!=16) return NULL;
    nm_ctx *c=calloc(1,sizeof(*c));
    if (!c) return NULL;
    const int score=kind<=NM_FULL;
    c->kind=kind;
    c->capacity=(kind==NM_SMALL || kind==NM_EDGE_DECODE) ? 129 : 131072;
    c->d=kind==NM_SMALL ? 64 : 128;
    c->hkv=kind==NM_SMALL ? 1 : 8;
    c->pages=(c->capacity+(score ? 0 : 8)+15)/16;
    unsigned dh=c->d*c->hkv, h=dh*4, n=score ? LANES : 8;
    size_t cache=(size_t)c->pages*16*dh/32*(kind==NM_EDGE_DECODE ? 64 : 34);
    c->size[K0]=c->size[V0]=cache;
    c->size[PAGE]=4*c->pages;
    c->size[X0]=c->size[X1]=c->size[GATE]=4*h*n;
    c->size[TK]=c->size[TV]=4*dh*n*(score ? INITIAL_TAIL : 1);
    /* Decode partial slots = (Hq/hpt)*S*16; hpt >= 2. */
    c->size[PM]=c->size[PL]=4*(score ? n : 8)*4*c->hkv*128;
    c->size[ACC]=c->size[PM]*c->d;
    if (score) {
        c->vocab=kind==NM_SMALL ? 257 : 262144;
        c->size[K1]=c->size[V1]=cache;
        c->size[WEIGHT]=(size_t)c->vocab*(h/32)*34;
        c->size[LENGTH]=c->size[OFFSET]=c->size[COUNTS]=c->size[NF]=4*n;
        c->size[IDS]=c->size[LOGITS]=c->size[LP]=4*n*NM3C_LABELS;
        c->size[SUMMARY]=16*n*((c->vocab+255)/256);
    }
#ifdef NM_LIVE
    if (!sources || gpu_open(c,sources)) { nm_close(c); return NULL; }
#else
    (void)sources;
    for (int i=0;i<NBUFS;++i) if (c->size[i] && !(c->mem[i]=calloc(1,c->size[i]))) {
        nm_close(c); return NULL;
    }
#endif
    for (unsigned i=0;i<c->pages;++i) ((uint32_t *)c->mem[PAGE])[i]=i;
    init_cache(c,kind!=NM_EDGE_DECODE);
    if (score) {
        quantized(c->mem[WEIGHT],c->size[WEIGHT],0x20261220,0x0800);
        c->original_scale=last_row(c)->d;
    }
    return c;
}
nm_ctx *nm_open(uint32_t kind, const char *const *sources) {
#ifdef NM_LIVE
    /* A device gets a context only after it passed the startup check. */
    if (!startup.passed) return NULL;
#endif
    return open_context(kind,sources);
}
int nm_upload(nm_ctx *c, uint32_t slot, const uint8_t *data, size_t bytes) {
    if (!c || !data || slot>2 || !c->size[2*slot]) return NM_ERROR;
    unsigned i=slot*2;
    size_t n=c->size[i];
    if (c->kind==NM_EDGE_DECODE && bytes==n/32*34) {
        c->cache_q8=1;
        n=bytes/2;
    } else {
        if (bytes != n*(slot==2 ? 1 : 2)) return NM_ERROR;
        if (c->kind==NM_EDGE_DECODE) c->cache_q8=0;
    }
    memcpy(c->mem[i],data,n);
    if (slot==2) { c->original_scale=last_row(c)->d; c->fault=0; }
    else memcpy(c->mem[i+1],data+n,n);
    return NM_OK;
}
int nm_freeze(nm_ctx *c) {
    if (!c) return NM_ERROR;
    for (int i=0;i<=WEIGHT;++i) if (c->size[i]) {
        if (!c->frozen[i]) c->frozen[i]=malloc(c->size[i]);
        if (!c->frozen[i]) return NM_ERROR;
        memcpy(c->frozen[i],c->mem[i],c->size[i]);
    }
    return NM_OK;
}
int nm_readonly(nm_ctx *c) {
    if (!c) return NM_ERROR;
    for (int i=0;i<=WEIGHT;++i) if (c->size[i]) {
        if (!c->frozen[i]) return NM_ERROR;
        if (memcmp(c->frozen[i],c->mem[i],c->size[i])) return NM_MISMATCH;
    }
    return NM_OK;
}
int nm_residency(nm_ctx *c, int enabled) {
#ifdef NM_LIVE
    return c && c->kind==NM_FULL ? gpu_hint(c,enabled) : NM_ERROR;
#else
    (void)c; (void)enabled;
    return NM_ERROR;
#endif
}
int nm_fault(nm_ctx *c, uint32_t fault) {
    if (!c || !c->vocab || fault>2) return NM_ERROR;
    c->fault=fault;
    last_row(c)->d=fault==1 ? 0x7e00 : fault==2 ? 0x7c00 : c->original_scale;
    return NM_OK;
}
static uint32_t depth_s(uint32_t depth) {
    return depth>=65536 ? 128 : depth>=16384 ? 64 : 32;
}
/* Deterministic Hybrid frontier projection; no lane index, pass size or
 * neighbouring state enters a row. Each later query IS the previous SDPA
 * result. Ragged, private tail KV is reused across layers like the gate. */
static int project(nm_ctx *c, uint32_t k, const nm_row *rows) {
    unsigned dh=c->d*c->hkv, h=dh*4, tok=0;
    /* Tail offsets address a packed pass, not fixed-size lane slots. */
    size_t total=0;
    for (unsigned r=0;r<k;++r) {
        if (rows[r].closing>131072-total) return NM_ERROR;
        total+=rows[r].closing;
    }
    size_t bytes=total*dh*4;
    for (int i=TK; i<=TV; ++i) if (bytes>c->size[i]) {
#ifdef NM_LIVE
        if (gpu_buffer(c,i,bytes)) return NM_ERROR;
#else
        void *next=realloc(c->mem[i],bytes);
        if (!next) return NM_ERROR;
        c->mem[i]=next;
#endif
        c->size[i]=bytes;
    }
    for (unsigned r=0; r<k; ++r) {
        const nm_row *a=rows+r;
        if (!a->count || a->count>64) return NM_ERROR;
        for (unsigned j=0;j<a->count;++j) if (a->ids[j]>=c->vocab) return NM_ERROR;
        if (a->q) {
            if (!a->gate || (a->closing && (!a->tail_k || !a->tail_v))) return NM_ERROR;
            memcpy((float *)c->mem[X0]+r*h,a->q,h*4);
            memcpy((float *)c->mem[GATE]+r*h,a->gate,h*4);
            if (a->closing) {
                memcpy((float *)c->mem[TK]+tok*dh,a->tail_k,a->closing*dh*4);
                memcpy((float *)c->mem[TV]+tok*dh,a->tail_v,a->closing*dh*4);
            }
        } else {
            if (a->gate || a->tail_k || a->tail_v) return NM_ERROR;
            uint64_t seed=0x1234abcd;
            for (unsigned i=0;i<9;++i) { seed^=a->state[i]; seed=next64(&seed); }
            fill((float *)c->mem[X0]+r*h,h,&seed);
            fill((float *)c->mem[GATE]+r*h,h,&seed);
            fill((float *)c->mem[TK]+tok*dh,a->closing*dh,&seed);
            fill((float *)c->mem[TV]+tok*dh,a->closing*dh,&seed);
        }
        ((uint32_t *)c->mem[OFFSET])[r]=tok;
        ((uint32_t *)c->mem[LENGTH])[r]=a->closing;
        ((uint32_t *)c->mem[COUNTS])[r]=a->count;
        memcpy((uint32_t *)c->mem[IDS]+r*64,a->ids,a->count*4);
        tok+=a->closing;
    }
    memset(c->mem[NF],0xff,k*4);
    memset(c->mem[LP],0xff,k*64*4);
    return NM_OK;
}
static int reference(nm_ctx *c, nm3b_params p, nm_params head, unsigned legacy,
                     double *fp64, nm_poll poll, void *cookie) {
    void **m=c->mem;
    nm3b_fixture f={p,m[X0],m[GATE],m[TK],m[TV],m[OFFSET],m[LENGTH],m[PAGE],
                    m[K0],m[V0],c->size[K0],c->pages,(uint32_t)(c->size[TK]/(4*p.Hkv*p.D))};
    size_t n=(size_t)p.K*head.H;
    double *y=fp64 ? malloc(n*sizeof(double)) : NULL;
    if (fp64 && !y) return NM_ERROR;
    for (unsigned l=0;l<LAYERS;++l) {
        f.kc=m[K0+2*(l&1)]; f.vc=m[V0+2*(l&1)];
        f.q=m[X0+(l&1)];
        float *out=m[X0+((l+1)&1)];
        if (fp64) {
            /* Independent double attention at each layer. Round once at the
             * FP32 query boundary, as required by the next oracle's ABI. */
            if (nm3b_score_naive_fp64(&f,y)) { free(y); return NM_ERROR; }
            for (size_t i=0;i<n;++i) out[i]=(float)y[i];
        } else if ((legacy ? nm3b_score_w1_serial_oracle : nm3b_score_grouped_oracle)(&f,out)) {
            return NM_ERROR;
        }
        if (poll && poll(cookie,l+1)) { free(y); return NM_STOP; }
    }
    free(y);
    nm_fixture lm={head,m[WEIGHT],m[X0+(LAYERS&1)],m[COUNTS],m[IDS],NULL};
    if (fp64) return nm_fp64(&lm,fp64);
    nm_result result={m[SUMMARY],m[LOGITS],m[LP],m[NF]};
    nm_oracle(&lm,!legacy,result);
    return NM_OK;
}
int nm_prepare(nm_ctx *c, uint32_t prefix, uint32_t k, uint32_t legacy,
               const nm_row *rows, nm3b_params *attention, nm_params *head) {
    if (!c || !c->vocab || prefix>c->capacity || !k || k>LANES || legacy>1 ||
        (legacy && k!=1) || !rows || project(c,k,rows)) return NM_ERROR;
    *attention=(nm3b_params){k,c->hkv*4,c->hkv,c->d,prefix,depth_s(prefix),1,1,
                             legacy ? 1u : 8u,k>8,c->d==64 ? 0.125f : 0x1.6a09e6p-4f};
    *head=(nm_params){c->vocab,attention->Hq*c->d,k,(c->vocab+255)/256,64};
    return NM_OK;
}
int nm_score(nm_ctx *c, uint32_t prefix, uint32_t k, uint32_t legacy, uint32_t mode,
             const nm_row *rows, nm_scores *scores, double *fp64, double *gpu_ms,
             nm_poll poll, void *cookie) {
    nm3b_params p;
    nm_params head;
    if (mode>NM_DOUBLE || (mode==NM_DOUBLE && !fp64) || !scores || !gpu_ms ||
        nm_prepare(c,prefix,k,legacy,rows,&p,&head)) return NM_ERROR;
    *gpu_ms=0;
    int rc;
#ifdef NM_LIVE
    if (mode==NM_RUN) rc=gpu_score(c,p,head,legacy,gpu_ms,poll,cookie);
    else
#endif
    rc=reference(c,p,head,legacy,mode==NM_DOUBLE ? fp64 : NULL,poll,cookie);
    if (rc || mode==NM_DOUBLE) return rc;
    for (unsigned i=0;i<k;++i) {
        scores[i].nf=((uint32_t *)c->mem[NF])[i];
        /* Diagnostic faults must trip Pass 2 itself. A sentinel NaN in
         * unfilled output cannot substitute for the device-written flag. */
        if (c->fault && scores[i].nf!=1) return NM_MISMATCH;
        memcpy(scores[i].lp,(float *)c->mem[LP]+i*64,rows[i].count*4);
    }
    return NM_OK;
}

static void decode_reference(nm_ctx *c, const nm21_split_params *p, unsigned baseline,
                             void **kv, float *out) {
    void **m=c->mem;
    (baseline ? nm21_sdpa_splitk : p->L==1 ? nm23_sdpa_w1_regpage_oracle : nm22_sdpa_coop_g4_oracle)
        (p,m[X0],m[TK],m[TV],m[GATE],kv[K0],kv[V0],m[PAGE],m[PM],m[PL],m[ACC],out);
}
/* Production dispatch parameters; S=0 selects the pinned split policy. */
static nm21_split_params decode_params(uint32_t base, uint32_t width, uint32_t q8,
                                       uint32_t baseline, uint32_t splits, uint32_t gated) {
    if (!splits) splits=baseline ? 32 : width==1 ? depth_s(base) : base>=16384 ? 64 : 32;
    nm21_split_params p={width,32,8,128,base,(!baseline && width==1) ? 4u : 2u,
                         gated,0,0x1.6a09e6p-4f,splits,q8,0};
    return p;
}
int nm_decode(nm_ctx *c, uint32_t base, uint32_t width, uint32_t q8, uint32_t baseline,
              uint32_t splits, uint32_t iters, uint32_t check, const float *q,
              const float *key, const float *value, const float *gate, float *out,
              double *gpu_ms, double *max_error) {
    if (!c || c->kind<NM_EDGE_DECODE || base>c->capacity || (width!=1 && width!=8) ||
        q8>1 || (!q8 && c->kind==NM_LONG_DECODE) || baseline>1 || !iters || !q ||
        !key || !value || !out || !gpu_ms || !max_error || splits>(baseline ? 32u : 128u)) return NM_ERROR;
    nm21_split_params p=decode_params(base,width,q8,baseline,splits,gate!=NULL);
    if (q8!=c->cache_q8) init_cache(c,q8);
    if (check && nm_freeze(c)) return NM_ERROR;
    size_t n=width*4096;
    void **m=c->mem;
    memcpy(m[X0],q,n*4);
    /* 1/4 as many KV elements as query elements, 4 bytes per element. */
    memcpy(m[TK],key,n);
    memcpy(m[TV],value,n);
    if (gate) memcpy(m[GATE],gate,n*4);
    *gpu_ms=0; *max_error=0;
    if (check) memset(m[X1],0xff,n*4);
#ifdef NM_LIVE
    if (gpu_decode(c,p,baseline,iters,gpu_ms)) return NM_ERROR;
#else
    for (unsigned i=0;i<iters;++i) decode_reference(c,&p,baseline,m,m[X1]);
#endif
    memcpy(out,m[X1],n*4);
    if (check) {
        if (memcmp(q,m[X0],n*4) || memcmp(key,m[TK],n) || memcmp(value,m[TV],n) ||
            (gate && memcmp(gate,m[GATE],n*4))) return NM_MISMATCH;
        for (unsigned i=0;i<c->pages;++i)
            if (((uint32_t *)m[PAGE])[i]!=i) return NM_MISMATCH;
        float *ref=malloc(n*4);
        double *d=malloc(n*sizeof(double));
        if (!ref || !d) { free(ref); free(d); return NM_ERROR; }
        decode_reference(c,&p,baseline,c->frozen,ref);
        int bad=memcmp(ref,out,n*4)!=0 || nm_readonly(c);
        nm21_sdpa_naive(&p,q,key,value,gate,c->frozen[K0],c->frozen[V0],m[PAGE],d);
        for (size_t i=0;i<n;++i) {
            double error=fabs(d[i]-out[i]);
            if (!(error<1e-5)) bad=1;
            if (error>*max_error) *max_error=error;
        }
        free(ref); free(d);
        if (bad) return NM_MISMATCH;
    }
    return NM_OK;
}

/* ---- Startup parity check ----
 * A candidate runs each fixed case on the check's own small contexts; the C99
 * oracle runs the same inputs; every gating output must have the same bytes
 * (memcmp), and the check stops at the first gating difference. Advisory
 * outputs are compared the same way and counted, never stopping the run or
 * deciding `passed`. The candidate is the device in a live build and the
 * oracle itself in the self-test. Nothing the candidate writes leaves these
 * contexts: a caller sees only the report. */
typedef struct nm_candidate nm_candidate;
struct nm_candidate {
    int (*score)(nm_candidate *self, nm_ctx *c, nm3b_params p, nm_params head,
                 uint32_t legacy, nm_poll poll);
    int (*decode)(nm_candidate *self, nm_ctx *c, nm21_split_params p, uint32_t baseline);
    uint32_t calls, flip_case, flip_output; /* flip_*: oracle self-test only */
};
typedef struct {
    const char *name;
    uint32_t prefix, k, legacy, cancellable, long_tail;
} score_case;
typedef struct {
    const char *name;
    uint32_t base, width, q8, baseline, splits, gated;
} decode_case;
enum { SCORE_OUTPUTS = 6, DECODE_OUTPUTS = 4, SNAPSHOT = 65536 };
enum { GATING, ADVISORY };
/* Outputs in comparison order, and the buffer the self-test flips for each.
 * The three score intermediates are advisory: the M4 Max record shows only
 * what a caller receives (log-probs, flags) bit-identical, so a difference in
 * an intermediate is reported, not refused. Every decode output gates. */
static const int score_slot[SCORE_OUTPUTS]={X0+(LAYERS&1),SUMMARY,LOGITS,LP,NF,K0};
static const int score_role[SCORE_OUTPUTS]={ADVISORY,ADVISORY,ADVISORY,GATING,GATING,GATING};
static const char *const score_output[SCORE_OUTPUTS]={
    "final attention output","tile summaries","label logits","log-probs",
    "non-finite flags","KV banks and lm_head weights (read-only)"};
static const int decode_slot[DECODE_OUTPUTS]={X0,X1,K0,V0};
static const char *const decode_output[DECODE_OUTPUTS]={
    "inputs and page table (read-only)","attention output","K cache after append",
    "V cache after append"};
/* Small kinds only: NM_SMALL (D=64, Hq=4, Hkv=1, 257 rows, 129 positions)
 * for score; NM_EDGE_DECODE (the production D=128, Hq=32, Hkv=8 heads, 129
 * positions) for decode. Shapes stay inside those of the conformance suites. */
static const score_case score_cases[]={
    {"score K=1 prefix=33 legacy: serial prefix, baseline head",33,1,1,0,0},
    {"score K=1 prefix=19 closing=301: k1 register-page prefix, wide_b1 head",19,1,0,0,1},
    {"score K=2 prefix=0: grouped prefix, wide_b2 head",0,2,0,0,0},
    {"score K=3 prefix=129: grouped prefix, wide_b4 head",129,3,0,0,0},
    {"score K=8 prefix=33 cancellable: one command buffer a layer, wide_b8 head",33,8,0,1,0},
    {"score K=12 prefix=33: grouped prefix, wide_b8 and wide_b4 heads",33,12,0,0,0},
    {"score K=17 prefix=33: grouped prefix, coop_b32 head",33,17,0,0,0},
    {"score K=32 prefix=33: grouped prefix, coop_b32 head",33,32,0,0,0},
};
static const decode_case decode_cases[]={
    {"decode fp16 W=1 base=129: v21 split-K baseline",129,1,0,1,0,1},
    {"decode fp16 W=1 base=17: v24 W=1 register page",17,1,0,0,0,1},
    {"decode fp16 W=8 base=0: v21 split-K baseline",0,8,0,1,0,1},
    {"decode fp16 W=8 base=31 S=64: v23 cooperative",31,8,0,0,64,1},
    {"decode q8 W=1 base=16: v21 split-K baseline",16,1,1,1,0,1},
    {"decode q8 W=1 base=129 S=128: v24 W=1 register page",129,1,1,0,128,1},
    {"decode q8 W=8 base=15: v21 split-K baseline",15,8,1,1,0,1},
    {"decode q8 W=8 base=129: v23 cooperative",129,8,1,0,0,1},
    {"decode q8 W=1 base=1 no gate: v24 W=1 register page",1,1,1,0,0,0},
    {"decode q8 W=8 base=32 no gate: v23 cooperative",32,8,1,0,0,0},
};
#define SCORE_CASES ((uint32_t)(sizeof(score_cases)/sizeof(score_cases[0])))
#define DECODE_CASES ((uint32_t)(sizeof(decode_cases)/sizeof(decode_cases[0])))
#define DECODE_VECTORS (32768+8192+8192+32768)

static void check_reset(nm_check *r) {
    memset(r,0,sizeof(*r));
    r->live=(uint32_t)nm_live();
    r->failed_case=UINT32_MAX;
    snprintf(r->contract,sizeof(r->contract),"%s",NM_CHECK_CONTRACT);
}
static int setup_fail(nm_check *r, const char *what) {
    snprintf(r->failure,sizeof(r->failure),"%s",what);
    return NM_ERROR;
}
static int case_fail(nm_check *r, uint32_t index, const char *name, const char *what) {
    r->failed_case=index;
    snprintf(r->failure,sizeof(r->failure),"case %u (%s): %s",(unsigned)index,name,what);
    return NM_MISMATCH;
}
/* One comparison: the exact bytes. A binary32 output also measures the largest
 * |candidate - oracle| over its differing values. A gating difference fails
 * the case; an advisory one is counted, the first kept as a sentence. */
static int compare(nm_check *r, uint32_t index, const char *name, const char *output,
                   const unsigned char *oracle, const unsigned char *candidate, size_t bytes,
                   int floats, int role) {
    char what[200];
    size_t first=0;
    double worst=0;
    if (role==ADVISORY) ++r->advisory_comparisons;
    else ++r->comparisons;
    if (!memcmp(oracle,candidate,bytes)) return NM_OK;
    while (oracle[first]==candidate[first]) ++first;
    if (floats) {
        for (size_t i=0;i+4<=bytes;i+=4) {
            float a, b;
            double d;
            if (!memcmp(oracle+i,candidate+i,4)) continue;
            memcpy(&a,oracle+i,4);
            memcpy(&b,candidate+i,4);
            d=fabs((double)a-(double)b);
            if (isnan(d)) d=HUGE_VAL;
            if (d>worst) worst=d;
        }
        snprintf(what,sizeof(what),"%s: bits differ from the C99 oracle at byte %zu of %zu "
                 "(max |diff| %.9g)",output,first,bytes,worst);
    } else {
        snprintf(what,sizeof(what),"%s: bits differ from the C99 oracle at byte %zu of %zu",
                 output,first,bytes);
    }
    if (role==ADVISORY) {
        if (r->advisory_mismatches++==0)
            snprintf(r->advisory_first_mismatch,sizeof(r->advisory_first_mismatch),
                     "case %u (%s): %s",(unsigned)index,name,what);
        return NM_OK;
    }
    if (worst>r->max_abs_diff) r->max_abs_diff=worst;
    return case_fail(r,index,name,what);
}
static int never_stop(void *cookie, uint32_t finished_layers) {
    (void)cookie; (void)finished_layers;
    return 0;
}
static void flip_bit(nm_candidate *self, nm_ctx *c, const int *slot, uint32_t outputs) {
    if (self->calls==self->flip_case && self->flip_output<outputs)
        ((unsigned char *)c->mem[slot[self->flip_output]])[0]^=1u;
    ++self->calls;
}
static int oracle_score(nm_candidate *self, nm_ctx *c, nm3b_params p, nm_params head,
                        uint32_t legacy, nm_poll poll) {
    int rc=reference(c,p,head,legacy,NULL,poll,NULL);
    flip_bit(self,c,score_slot,SCORE_OUTPUTS);
    return rc;
}
static int oracle_decode(nm_candidate *self, nm_ctx *c, nm21_split_params p, uint32_t baseline) {
    decode_reference(c,&p,baseline,c->mem,c->mem[X1]);
    flip_bit(self,c,decode_slot,DECODE_OUTPUTS);
    return NM_OK;
}
#ifdef NM_LIVE
static int device_score(nm_candidate *self, nm_ctx *c, nm3b_params p, nm_params head,
                        uint32_t legacy, nm_poll poll) {
    double ms=0;
    ++self->calls;
    return gpu_score(c,p,head,legacy,&ms,poll,NULL);
}
static int device_decode(nm_candidate *self, nm_ctx *c, nm21_split_params p, uint32_t baseline) {
    double ms=0;
    ++self->calls;
    return gpu_decode(c,p,baseline,1,&ms);
}
#endif

/* Conformance rows (no projection pointers): distinct label ids below 256,
 * 64, 3 or 17 labels a row, closing lengths 1..7 or one tail of 301. */
static void score_rows(const score_case *s, uint32_t index, nm_row *rows) {
    for (uint32_t r=0;r<s->k;++r) {
        nm_row *x=rows+r;
        memset(x,0,sizeof(*x));
        x->q=x->gate=x->tail_k=x->tail_v=NULL;
        for (uint32_t j=0;j<9;++j) x->state[j]=((index*64u+r+1u)*0x9e3779b9u)^(j*0x85ebca6bu);
        x->closing=(s->long_tail && r+1==s->k) ? 301u : 1u+(r*5u+index)%7u;
        x->count=r%3==0 ? 64u : r%3==1 ? 3u : 17u;
        for (uint32_t j=0;j<x->count;++j) x->ids[j]=(j*97u+r*31u+5u)%256u;
    }
}
/* Project the rows and poison the outputs that the projection leaves stale,
 * so that each compared word was written by the run under test. */
static int score_inputs(nm_ctx *c, const score_case *s, const nm_row *rows,
                        nm3b_params *p, nm_params *head) {
    if (nm_prepare(c,s->prefix,s->k,s->legacy,rows,p,head)) return NM_ERROR;
    memset(c->mem[SUMMARY],0xff,(size_t)s->k*head->T*sizeof(nm_summary));
    memset(c->mem[LOGITS],0xff,(size_t)s->k*NM3C_LABELS*4);
    return NM_OK;
}
/* The value outputs of a score call, packed: final attention output [K,Hq,D],
 * tile summaries [K,T], label logits and log-probs of each row's labels,
 * non-finite flags [K]. */
static int score_snapshot(nm_ctx *c, const nm_row *rows, uint32_t k, unsigned char *out,
                          size_t *bytes) {
    size_t labels=0;
    for (uint32_t r=0;r<k;++r) labels+=rows[r].count;
    bytes[0]=(size_t)k*c->hkv*4*c->d*4;
    bytes[1]=(size_t)k*((c->vocab+255)/256)*sizeof(nm_summary);
    bytes[2]=bytes[3]=labels*4;
    bytes[4]=(size_t)k*4;
    if (bytes[0]+bytes[1]+bytes[2]+bytes[3]+bytes[4]>SNAPSHOT) return NM_ERROR;
    memcpy(out,c->mem[score_slot[0]],bytes[0]);
    out+=bytes[0];
    memcpy(out,c->mem[SUMMARY],bytes[1]);
    out+=bytes[1];
    for (int s=2;s<4;++s) {
        for (uint32_t r=0;r<k;++r) {
            memcpy(out,(const float *)c->mem[score_slot[s]]+(size_t)r*NM3C_LABELS,rows[r].count*4);
            out+=rows[r].count*4;
        }
    }
    memcpy(out,c->mem[NF],bytes[4]);
    return NM_OK;
}
static int score_run(nm_candidate *cand, nm_ctx *c, uint32_t index, unsigned char *snap,
                     nm_check *r) {
    const score_case *s=score_cases+index;
    nm_row rows[LANES];
    nm3b_params p;
    nm_params head;
    size_t bytes[SCORE_OUTPUTS-1], at=0;
    unsigned char *oracle=snap, *candidate=snap+SNAPSHOT;
    score_rows(s,index,rows);
    if (score_inputs(c,s,rows,&p,&head)) return case_fail(r,index,s->name,"the inputs were refused");
    if (reference(c,p,head,s->legacy,NULL,NULL,NULL) || score_snapshot(c,rows,s->k,oracle,bytes))
        return case_fail(r,index,s->name,"the C99 oracle did not run");
    for (uint32_t i=0;i<s->k;++i)
        if (((const uint32_t *)c->mem[NF])[i])
            return case_fail(r,index,s->name,"the C99 oracle gave a non-finite score");
    /* The candidate on freshly projected inputs, the KV banks and weights frozen. */
    if (score_inputs(c,s,rows,&p,&head) || nm_freeze(c))
        return case_fail(r,index,s->name,"the inputs were refused");
    if (cand->score(cand,c,p,head,s->legacy,s->cancellable ? never_stop : NULL))
        return case_fail(r,index,s->name,"the candidate did not run");
    score_snapshot(c,rows,s->k,candidate,bytes);
    for (int o=0;o<SCORE_OUTPUTS-1;++o) {
        if (compare(r,index,s->name,score_output[o],oracle+at,candidate+at,bytes[o],
                    o==0 || o==2 || o==3,score_role[o])) return NM_MISMATCH;
        at+=bytes[o];
    }
    ++r->comparisons;
    if (nm_readonly(c)) {
        char what[160];
        snprintf(what,sizeof(what),"%s: bits changed during the candidate run",score_output[5]);
        return case_fail(r,index,s->name,what);
    }
    return NM_OK;
}
/* The xorshift stream of parity::Vectors: Q, new K, new V, gate. */
static void decode_vectors(float *x) {
    uint32_t s=31337;
    for (size_t i=0;i<DECODE_VECTORS;++i) {
        s^=s<<13; s^=s>>17; s^=s<<5;
        x[i]=(float)(int32_t)s/2147483648.f;
    }
}
/* As the checked mode of nm_decode: the candidate appends to the live cache,
 * the oracle to its snapshot; output and complete caches are compared. */
static int decode_run(nm_candidate *cand, nm_ctx *c, uint32_t index, const float *vectors,
                      float *ref, nm_check *r) {
    const decode_case *s=decode_cases+index;
    const uint32_t number=SCORE_CASES+index;
    const size_t n=(size_t)s->width*4096;
    const float *q=vectors, *key=vectors+32768, *value=key+8192;
    const float *gate=s->gated ? value+8192 : NULL;
    nm21_split_params p=decode_params(s->base,s->width,s->q8,s->baseline,s->splits,s->gated);
    void **m=c->mem;
    int moved;
    if (s->q8!=c->cache_q8) init_cache(c,s->q8);
    if (nm_freeze(c)) return case_fail(r,number,s->name,"no memory for the cache snapshot");
    memcpy(m[X0],q,n*4);
    memcpy(m[TK],key,n);
    memcpy(m[TV],value,n);
    if (gate) memcpy(m[GATE],gate,n*4);
    memset(m[X1],0xff,n*4);
    if (cand->decode(cand,c,p,s->baseline))
        return case_fail(r,number,s->name,"the candidate did not run");
    ++r->comparisons;
    moved=memcmp(q,m[X0],n*4) || memcmp(key,m[TK],n) || memcmp(value,m[TV],n) ||
          (gate && memcmp(gate,m[GATE],n*4));
    for (uint32_t i=0;i<c->pages;++i) if (((const uint32_t *)m[PAGE])[i]!=i) moved=1;
    if (moved) {
        char what[160];
        snprintf(what,sizeof(what),"%s: bits changed during the candidate run",decode_output[0]);
        return case_fail(r,number,s->name,what);
    }
    decode_reference(c,&p,s->baseline,c->frozen,ref);
    if (compare(r,number,s->name,decode_output[1],(const unsigned char *)ref,m[X1],n*4,1,GATING) ||
        compare(r,number,s->name,decode_output[2],c->frozen[K0],m[K0],c->size[K0],0,GATING) ||
        compare(r,number,s->name,decode_output[3],c->frozen[V0],m[V0],c->size[V0],0,GATING))
        return NM_MISMATCH;
    return NM_OK;
}
static int run_suite(nm_candidate *cand, const char *const *sources, nm_check *r) {
    unsigned char *snap=malloc(2*(size_t)SNAPSHOT);
    float *vectors=malloc(DECODE_VECTORS*sizeof(float)), *ref=malloc(8*4096*sizeof(float));
    nm_ctx *c=NULL;
    int rc=NM_OK;
    if (!snap || !vectors || !ref) rc=setup_fail(r,"no memory for the startup check");
    if (!rc && !(c=open_context(NM_SMALL,sources)))
        rc=setup_fail(r,"the startup check could not create its score context");
    for (uint32_t i=0;!rc && i<SCORE_CASES;++i) {
        ++r->cases;
        rc=score_run(cand,c,i,snap,r);
    }
    nm_close(c);
    c=NULL;
    if (!rc) decode_vectors(vectors);
    if (!rc && !(c=open_context(NM_EDGE_DECODE,sources)))
        rc=setup_fail(r,"the startup check could not create its decode context");
    for (uint32_t i=0;!rc && i<DECODE_CASES;++i) {
        ++r->cases;
        rc=decode_run(cand,c,i,vectors,ref,r);
    }
    nm_close(c);
    free(snap); free(vectors); free(ref);
    r->passed=rc==NM_OK;
    return rc;
}
int nm_startup_check(const char *const *sources, nm_check *report) {
    if (!startup_done) {
        check_reset(&startup);
#ifdef NM_LIVE
        if (!sources) {
            setup_fail(&startup,"no Metal shader sources were supplied");
        } else if (gpu_admit(sources,&startup)==NM_OK) {
            nm_candidate device={device_score,device_decode,0,UINT32_MAX,UINT32_MAX};
            run_suite(&device,sources,&startup);
        }
#else
        (void)sources;
        setup_fail(&startup,"no Metal device is live: this build runs only the C99 oracle on the CPU");
#endif
        startup_done=1;
    }
    if (report) *report=startup;
    return startup.passed ? NM_OK : NM_ERROR;
}
int nm_check_selftest(const char *const *sources, uint32_t flip_case, uint32_t flip_output,
                      nm_check *report) {
    nm_candidate oracle={oracle_score,oracle_decode,0,flip_case,flip_output};
    nm_check r;
    int rc;
    check_reset(&r);
    rc=run_suite(&oracle,sources,&r);
    if (report) *report=r;
    return rc;
}
