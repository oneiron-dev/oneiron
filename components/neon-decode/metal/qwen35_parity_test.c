// SPDX-License-Identifier: Apache-2.0
// Additional b13468 Metal arithmetic contracts. Run alongside, not instead
// of, the unchanged CPU-reference suite. No model or Apple SDK required.
#include "qwen35_blocks.h"
#include <stdio.h>
#include <stdlib.h>

static unsigned checks;
#define CHECK(condition) do { ++checks; if (!(condition)) { \
    fprintf(stderr, "%s:%d: %s failed\n", __FILE__, __LINE__, #condition); exit(1); \
} } while (0)

static unsigned seed = 1429;
static unsigned next(void) { seed = seed*1664525u + 1013904223u; return seed >> 8; }
static void put16(uint8_t *p, unsigned h) { p[0] = (uint8_t)h; p[1] = (uint8_t)(h >> 8); }

// Halfway and just-above-halfway subnormal cases. Unlike the matrix
// reader, stock's CPU token gather retains all the bits of the scale.
static void stage(void) {
    uint8_t b[144] = {0};
    b[4] = b[5] = 3;
    b[16] = 0x55;
    uint8_t six[210]={0};float unpacked[16];
    six[128]=2; six[192]=255; put16(six+208,0x3c00); // code 32, scale -1
    q_unpack16(six,14,0,0,unpacked);
    CHECK(signbit(q_read_elem(six,14,0)) && !signbit(q_stage_elem(six,14,0,0)));
    CHECK(unpacked[0]==0.f && !signbit(unpacked[0]));
    for (unsigned h = 0x400; h < 0x1400; ++h) {
        put16(b, h);
        float d = q35_h2f((uint16_t)h);
        // d/16 in units of the smallest half; ties to even, no q35_f2h.
        float units = nearbyintf(ldexpf(d,20));
        float rounded = ldexpf(units,-20);
        CHECK(q_stage_elem(b,12,0,0) == 15*d);
        CHECK(q_stage_elem(b,12,32,0) == 15*rounded);
        CHECK(q_stage_elem(b,12,32,1) == 15*d);
        CHECK(q_stage_d(d,13,1,0) == d/16.f);
    }
}

static void packed(unsigned kind) {
    enum { N=4096 };
    float x[N], row[N]; uint8_t w[34*N/32];
    unsigned nb = (unsigned)q35_row_bytes(kind,N), step = (unsigned)q35_block_bytes(kind);
    CHECK(nb <= sizeof(w) && step > 0);
    for (unsigned i=0;i<nb;i++) w[i]=(uint8_t) next();
    // Dyadic small integer data keep dot sums exact. Deliberately vary
    // signs, high-bit planes and scale bytes, including borrowed bits.
    for (unsigned i=0;i<nb;i+=step) {
        put16(w+i+(kind==14?208:0),q35_f2h(1.f/1024));
        if (kind==12 || kind==13) put16(w+i+2,q35_f2h(1.f/512));
    }
    CHECK(q35_dequant(kind,w,nb,row,N)==0);
    for (unsigned i=0;i<N;i++)x[i]=(float)((int)(next()%3)-1);
    unsigned lanes=kind==8?128:32;
    for (unsigned l=0;l<lanes;l++) {
        double ref=0;
        for (unsigned i=0;i<N;i++) {
            unsigned j=i%256, band=j/32, owner;
            if (kind==8) owner=(i/32%32)*4 + j%32/8;
            else if (kind==14) owner=(j/128)*16 + (j%32/4)*2 + i/256%2;
            else {
                unsigned s=(band/2%2)*4 + j%32/8;
                owner=kind==12 ? (i/256%4)*8+s : s*4+i/256%4;
            }
            if (owner==l)ref+=(double)x[i]*row[i];
        }
        float dot=kind==14?q_mv6(w,x,N,l):kind==8?q_mv8(w,x,N,l):q_mv45(w,x,N,l,kind==13);
        CHECK(dot==(float)ref);
    }
    if (kind==12) for(unsigned i=0;i<nb;i+=step)put16(w+i,0x0811);
    for(unsigned i=0;i<N;i+=16){
        float batch[16];q_unpack16(w,kind,i,0,batch);
        for(unsigned j=0;j<16;j++)CHECK(batch[j]==q_stage_elem(w,kind,i+j,0));
    }
}

static void scales_and_gates(void) {
    float eps=1.e-6f;
    for(unsigned n=128;n<=4096;n*=2){
        float x[4096],w[4096],out[4096],sum=0.f;
        for(unsigned i=0;i<n;i++){x[i]=(float)(i%4)*.03125f; w[i]=.75f;sum+=x[i]*x[i];}
        q35_rmsnorm(out,x,w,n,eps);
        CHECK(out[3]==(x[3]*q_rms_scale(sum,n,eps))*w[3]);
        q35_l2norm(out,x,n,eps);
        CHECK(out[3]==(x[3]*q_rms_scale(sum,n,eps/n))*(1.f/sqrtf((float)n)));
    }
    for(int i=-400;i<=100;i++){
        float x=(float)i*.25f;
        float v=q_softplus(x);
        float expected=q35_softplus(x);
        CHECK(fabsf(v-expected)<=3.e-7f*expected+1.e-37f);
        CHECK(fabsf(expf(-.5f*v)-q35_gdn_decay(x,0.f,-.5f))<2.e-7f);
    }
    // Four oldest-to-newest taps and GDN prediction after decay. An
    // adversarial row distinguishes contiguous and strided partials.
    float hist[]={-1.f,2.f,3.f}, taps[]={4.f,2.f,1.f,.5f}, x=6.f, conv;
    q35_conv1d_step(&conv,&x,hist,taps,1,4);
    CHECK(conv==6.f);
    float a[128]={0},q[128]={0},k[128]={0},v=2.f,o;
    a[0]=a[1]=a[2]=1.f;k[0]=0x1p25f;k[1]=-0x1p25f;k[2]=2.f;q[2]=1.f;
    float pred=0.f;
    for(unsigned i=0;i<4;i++)pred+=(a[i]*.5f)*k[i];
    float update=q_gdn_update(a[2]*.5f,q_gdn_delta(v,pred,.5f),k[2]);
    q35_gdn_step(a,q,k,&v,.5f,.5f,1.f,&o,128,1);
    CHECK(pred==1.f && update==1.5f && update==o);
}

static void rotation_and_kv(void) {
    // Shuffle form, not the algebraically equivalent plain a+b.
    volatile float a=1.f,b=-0x1.fffffep-1f;
    CHECK(q_fwht_lane(a,b,0)==0.f && a+b==0x1p-24f);
    CHECK(q_fwht_lane(2.f,-5.f,0)==-3.f && q_fwht_lane(-5.f,2.f,16)==7.f);
    float x[32]={0}; uint8_t b8[34];
    CHECK(q_kv_code(0.f,q_kv_scale(0.f))==0);
    CHECK(q_kv_code(.5f,1.f)==1 && q_kv_code(-.5f,1.f)==-1);
    x[0]=12.7f;
    for(unsigned i=1;i<32;i++)x[i]=(float)i*.1f-.05f;
    CHECK(q35_q8_0_quantize_row(x,b8,32)==0);
    float d=q_kv_scale(x[0]);
    CHECK(q_load_half(b8)==q_half_round(d));
    for(unsigned i=0;i<32;i++) CHECK(q_i8(b8[2+i])==q_kv_code(x[i],d));
    float raw=q_read_elem(b8,8,0);
    CHECK(raw!=q_half_round(raw));
    CHECK(q_half_round(raw)==12.6953125f);
    // Online max moves between stripes. Softmax uses unnormalized
    // float probabilities times staged half V, divides only at the end.
    float scores[]={-4.f,2.f,6.f,-1.f}, vals[]={raw,-.331f,.211f,-.6f};
    float m=-1.e30f, sum=0.f, out=0.f; double nr=0.,dr=0.;
    for(unsigned i=0;i<4;i+=2){
        float mx=fmaxf(m,fmaxf(scores[i],scores[i+1]));
        float r=expf(m-mx);out*=r;sum*=r;m=mx;
        for(unsigned j=i;j<i+2;j++){
            float e=expf(scores[j]-m);sum+=e;out+=e*q_half_round(vals[j]);
            nr+=exp(scores[j])*q_half_round(vals[j]);dr+=exp(scores[j]);
        }
    }
    CHECK(fabs(out/sum-nr/dr)<1.e-7);
}

int main(void) {
    stage();packed(12);packed(13);packed(14);packed(8);
    scales_and_gates();rotation_and_kv();
    printf("PASS: %u additional parity checks, 0 failures\n",checks);
    return 0;
}
