/* SPDX-License-Identifier: Apache-2.0 */
#include "neon_3abc_abi.h"
#include <assert.h>
#include <math.h>
#include <stdio.h>
#include <string.h>

static int stop(void *cookie, uint32_t n) {
    *(unsigned *)cookie=n;
    return n==7;
}
/* Same xorshift stream as parity::Vectors; check both 128K production
 * configurations before shipping, separately from sanitizer tests. */
static uint32_t state=31337;
static void populate(float *x, unsigned n) {
    for (unsigned i=0;i<n;++i) {
        state^=state<<13;state^=state>>17;state^=state<<5;
        x[i]=(float)(int32_t)state/2147483648.f;
    }
}
static int long_decode(void) {
    nm_ctx *c=nm_open(NM_LONG_DECODE,NULL);
    if (!c || nm_live()) return 1;
    static float q[32768],k[8192],v[8192],g[32768],out[32768];
    populate(q,32768);populate(k,8192);populate(v,8192);populate(g,32768);
    for(unsigned w=1;w<=8;w*=8) {
        double ms=0,err=0;
        int rc=nm_decode(c,131072,w,1,0,0,1,1,q,k,v,g,out,&ms,&err);
        printf("128K W=%u rc=%d max_error=%.12g\n",w,rc,err);fflush(stdout);
        if(rc) return rc;
    }
    nm_close(c);
    return 0;
}
int main(int argc,char **argv) {
    if (argc==2 && !strcmp(argv[1],"--long")) return long_decode();
    if (argc!=1) return 1;
    nm_ctx *c=nm_open(NM_SMALL,NULL);
    assert(c && !nm_live() && !nm_freeze(c));
    double ms=0, v[32*64]={0}, worst=0;
    nm_row x[32]={0};
    nm_scores y[32]={0}, singles[32]={0};
    for (unsigned i=0;i<32;++i) {
        x[i].state[7]=17+i;
        x[i].count=3; x[i].closing=i==31 ? 301 : i%7;
        x[i].ids[0]=255; x[i].ids[1]=17;
        assert(!nm_score(c,33,1,0,NM_EXACT,x+i,singles+i,NULL,&ms,NULL,NULL));
    }
    for (unsigned k=1;k<=32;++k) {
        assert(!nm_score(c,33,k,0,NM_RUN,x,y,NULL,&ms,NULL,NULL));
        for (unsigned i=0;i<k;++i) assert(!y[i].nf && !memcmp(y[i].lp,singles[i].lp,12));
    }
    assert(!nm_score(c,33,32,0,NM_DOUBLE,x,y,v,&ms,NULL,NULL));
    for (unsigned i=0;i<32;++i) for (unsigned j=0;j<3;++j) {
        double err=fabs(y[i].lp[j]-v[i*64+j]);
        assert(err<1e-5); if (err>worst) worst=err;
    }
    assert(!nm_score(c,33,1,1,NM_RUN,x,y,NULL,&ms,NULL,NULL) && !y[0].nf);
    assert(!nm_readonly(c));
    for (unsigned fault=1;fault<=2;++fault) {
        assert(!nm_fault(c,fault) && nm_readonly(c)==NM_MISMATCH);
        assert(!nm_score(c,33,2,0,NM_RUN,x,y,NULL,&ms,NULL,NULL) && y[0].nf==1 && y[1].nf==1);
    }
    assert(!nm_fault(c,0) && !nm_readonly(c));
    unsigned done=0;
    assert(nm_score(c,33,4,0,NM_RUN,x,y,NULL,&ms,stop,&done)==NM_STOP && done==7);
    assert(nm_score(c,33,33,0,NM_RUN,x,y,NULL,&ms,NULL,NULL)==NM_ERROR);
    x[0].ids[0]=257;
    assert(nm_score(c,33,1,0,NM_RUN,x,y,NULL,&ms,NULL,NULL)==NM_ERROR);
    nm_close(c);
    c=nm_open(NM_EDGE_DECODE,NULL);
    static float q[8*4096], key[8*1024], value[8*1024], out[8*4096];
    for (unsigned j=0;j<8*4096;++j) q[j]=(float)((int)(j%43)-21)/27;
    for (unsigned j=0;j<8*1024;++j) { key[j]=q[j]; value[j]=q[j+71]; }
    for (unsigned a=0;a<=1;++a) for (unsigned w=1;w<=8;w*=8) for (unsigned m=0;m<=1;++m) {
        double error=0;
        assert(!nm_decode(c,129,w,m,a,0,1,1,q,key,value,q,out,&ms,&error));
        if (error>worst) worst=error;
    }
    nm_close(c);
    printf("C99 bridge: 36L K=1..32, refusal, cancellation, decode PASS; max |FP64 diff| %.9g\n",worst);
    return 0;
}
