// SPDX-License-Identifier: Apache-2.0
// Separate library namespaces; the three heads intentionally export the same
// Pass-2 name. Only immutable pipeline state is shared between contexts.
#import <Foundation/Foundation.h>
#import <Metal/Metal.h>
#include "bridge_internal.h"
#include <cstdio>
#include <cstring>
#include <new>

using Buffer = id<MTLBuffer>;
using PS = id<MTLComputePipelineState>;
using Encoder = id<MTLComputeCommandEncoder>;
static_assert(sizeof(nm21_split_params)==48 && sizeof(nm3b_params)==44 && sizeof(nm_params)==20);
static_assert(sizeof(nm_check)==840);

enum { V21, REG, COOP, SERIAL, GROUPED, K1REG, BASE, WIDE, B32, LIBRARIES };
// A device qualifies by capability here and by the startup parity check
// (neon_3abc_cpu_oracle.c), never by its name.
struct Programs {
    id<MTLDevice> dev;
    PS split[3][2], merge[3], prefix[2][2], tail[2][2], prefix_k1[2];
    PS baseline, wide[9], coop16, coop32, reduce[3];
    bool ok=false;
    unsigned family=0;
    char device_name[128]={}, reason[256]={};

    void refuse(const char *why) {
        snprintf(reason,sizeof(reason),"%s",why);
        fprintf(stderr,"%s\n",reason);
    }
    PS pipeline(id<MTLLibrary> lib,const char *name,bool single=false) {
        NSError *err=nil;
        auto fn=[lib newFunctionWithName:[NSString stringWithUTF8String:name]];
        PS ps=fn ? [dev newComputePipelineStateWithFunction:fn error:&err] : nil;
        if (!ps || [ps threadExecutionWidth]!=32 || [ps maxTotalThreadsPerThreadgroup] < (single?1u:256u)) {
            snprintf(reason,sizeof(reason),"pipeline %s is unusable: %s",name,
                     err ? [[err localizedDescription] UTF8String] : !ps ? "the function or its pipeline is missing" :
                     "threadExecutionWidth is not 32 or maxTotalThreadsPerThreadgroup is too small");
            fprintf(stderr,"%s\n",reason);
            return nil;
        }
        fprintf(stderr,"%s static_TG=%lu\n",name,(unsigned long)[ps staticThreadgroupMemoryLength]);
        return ps;
    }
    explicit Programs(const char *const *sources) {
        dev=MTLCreateSystemDefaultDevice();
        if (!dev) { refuse("no Metal device: MTLCreateSystemDefaultDevice returned nil"); return; }
        const char *name=[[dev name] UTF8String];
        snprintf(device_name,sizeof(device_name),"%s",name ? name : "");
        for (unsigned n=10;n>=1;--n) {
            if ([dev supportsFamily:(MTLGPUFamily)(1000+n)]) { family=n; break; }
        }
        if (![dev supportsFamily:MTLGPUFamilyApple7]) { refuse("the GPU does not support MTLGPUFamilyApple7"); return; }
        MTLCompileOptions *opts=[[MTLCompileOptions alloc] init];
        opts.languageVersion=MTLLanguageVersion3_0;
        if (@available(macOS 15.0, *)) {
            opts.mathMode=MTLMathModeSafe;
            opts.mathFloatingPointFunctions=MTLMathFloatingPointFunctionsPrecise;
        } else { refuse("macOS 15.0 or later is required for the safe math mode and precise math functions"); return; }
        id<MTLLibrary> lib[LIBRARIES];
        for (int i=0;i<LIBRARIES;++i) {
            if (!sources[i]) { refuse("a Metal shader source is missing"); return; }
            NSError *err=nil;
            NSString *src=[NSString stringWithUTF8String:sources[i]];
            lib[i]=[dev newLibraryWithSource:src options:opts error:&err];
            if (!lib[i]) {
                snprintf(reason,sizeof(reason),"Metal library %d does not compile: %s",i,
                         err ? [[err localizedDescription] UTF8String] : "unavailable");
                fprintf(stderr,"%s\n",reason);
                return;
            }
        }
        const char *pass1[]={"neon_paged_sdpa_splitk_d128_%s", "neon_exact_d128_%s_l1_h4", "neon_coop_d128_%s_l8"};
        const char *pass2[]={"neon_paged_sdpa_reduce_d128","neon_exact_reduce_d128","neon_coop_reduce_d128"};
        char buf[96];
        for (int a=0;a<3;++a) {
            for (int mode=0;mode<2;++mode) {
                snprintf(buf,sizeof(buf),pass1[a],mode ? "q8" : "fp16");
                split[a][mode]=pipeline(lib[a],buf);
                if (!split[a][mode]) return;
            }
            merge[a]=pipeline(lib[a],pass2[a]);
            reduce[a]=pipeline(lib[BASE+a],"neon_score_reduce_logprobs",true);
            if (!merge[a] || !reduce[a]) return;
        }
        for (int a=0;a<2;++a) for (int d=0;d<2;++d) {
            snprintf(buf,sizeof(buf),"neon_score_prefix_d%d_q8_%s",d ? 128 : 64,a ? "16k" : "w1_h4");
            prefix[a][d]=pipeline(lib[SERIAL+a],buf);
            snprintf(buf,sizeof(buf),"neon_score_tail_reduce_d%d",d ? 128 : 64);
            tail[a][d]=pipeline(lib[SERIAL+a],buf);
            if (!prefix[a][d] || !tail[a][d]) return;
        }
        for (int d=0;d<2;++d) {
            snprintf(buf,sizeof(buf),"neon_score_prefix_d%d_q8_k1_regpage",d ? 128 : 64);
            prefix_k1[d]=pipeline(lib[K1REG],buf);
            if (!prefix_k1[d]) return;
            if ([prefix_k1[d] staticThreadgroupMemoryLength]!=0) {
                refuse("the k1 register-page prefix pipeline uses static threadgroup memory");
                return;
            }
        }
        baseline=pipeline(lib[BASE],"neon_score_lm_head_q8_0_tile");
        for (int m=1;m<=8;m*=2) {
            snprintf(buf,sizeof(buf),"neon_wide_b%d",m);
            wide[m]=pipeline(lib[WIDE],buf);
            if (!wide[m]) return;
        }
        coop16=pipeline(lib[B32],"neon_coop_b16");
        coop32=pipeline(lib[B32],"neon_coop_b32");
        if (!baseline || !coop16 || !coop32) return;
        if ([coop16 staticThreadgroupMemoryLength]>14*1024 || [coop32 staticThreadgroupMemoryLength]>22*1024) {
            refuse("the coop head pipelines need more static threadgroup memory than 14 KiB and 22 KiB");
            return;
        }
        ok=true;
    }
};
// One immutable set of pipelines a process, built by the first caller.
static Programs &shared_programs(const char *const *sources) {
    static Programs programs(sources);
    return programs;
}
int gpu_admit(const char *const *sources,nm_check *report) {
    @autoreleasepool {
        Programs &programs=shared_programs(sources);
        snprintf(report->device,sizeof(report->device),"%s",programs.device_name);
        report->apple_family=programs.family;
        if (!programs.ok) snprintf(report->failure,sizeof(report->failure),"%s",programs.reason);
        return programs.ok ? NM_OK : NM_ERROR;
    }
}
struct Device {
    Programs *ps;
    id<MTLCommandQueue> queue;
    Buffer b[NBUFS];
    id resident;
};
int gpu_buffer(nm_ctx *c,int i,size_t bytes) {
    @autoreleasepool {
        auto d=static_cast<Device *>(c->device);
        Buffer next=[d->ps->dev newBufferWithLength:bytes options:MTLResourceStorageModeShared];
        if (![next contents]) return NM_ERROR;
        d->b[i]=next;
        c->mem[i]=[next contents];
        return NM_OK;
    }
}
int gpu_open(nm_ctx *c,const char *const *sources) {
    @autoreleasepool {
        Programs &programs=shared_programs(sources);
        if (!programs.ok) return NM_ERROR;
        Device *d=new(std::nothrow) Device{};
        if (!d) return NM_ERROR;
        c->device=d;
        d->ps=&programs;
        d->queue=[programs.dev newCommandQueue];
        if (!d->queue) return NM_ERROR;
        for (int i=0;i<NBUFS;++i) if (c->size[i]) {
            if (gpu_buffer(c,i,c->size[i])) return NM_ERROR;
        }
        return NM_OK;
    }
}
int gpu_hint(nm_ctx *c,int enabled) {
#if defined(__MAC_15_0) || defined(NM_STUB_RESIDENCY)
    @autoreleasepool {
        if (@available(macOS 15.0, *)) {
            auto d=static_cast<Device *>(c->device);
            if (!enabled) {
                if (d->resident) [d->queue removeResidencySet:d->resident];
                d->resident=nil;
                return NM_OK;
            }
            if (d->resident) return NM_OK;
            uint64_t budget=256ull*1024*1024;
            for (int i=K0;i<=WEIGHT;++i) budget+=[d->b[i] length];
            if (budget>=[d->ps->dev recommendedMaxWorkingSetSize]) return NM_ERROR;
            NSError *err=nil;
            auto desc=[[MTLResidencySetDescriptor alloc] init];
            auto set=[d->ps->dev newResidencySetWithDescriptor:desc error:&err];
            if (!set) return NM_ERROR;
            for (int i=K0;i<=WEIGHT;++i) [set addAllocation:d->b[i]];
            [set commit];
            [d->queue addResidencySet:set];
            d->resident=set;
            return NM_OK;
        }
    }
#else
    (void)c; (void)enabled;
#endif
    return NM_ERROR;
}
void gpu_close(nm_ctx *c) {
    @autoreleasepool {
        auto d=static_cast<Device *>(c->device);
        if (d && d->resident) gpu_hint(c,0);
        delete d;
    }
}
static void dispatch(Encoder e,PS ps,unsigned n,unsigned threads=256) {
    [e setComputePipelineState:ps];
    [e dispatchThreadgroups:MTLSizeMake(n,1,1) threadsPerThreadgroup:MTLSizeMake(threads,1,1)];
}
static int finish(Encoder e,id<MTLCommandBuffer> cb,double *ms) {
    [e endEncoding];
    [cb commit];
    [cb waitUntilCompleted];
    if ([cb status]!=MTLCommandBufferStatusCompleted) {
        fprintf(stderr,"Metal command failure: %s\n",[[[cb error] localizedDescription] UTF8String]);
        return NM_ERROR;
    }
    *ms+=1000*([cb GPUEndTime]-[cb GPUStartTime]);
    return NM_OK;
}
#define BIND(i,j) [e setBuffer:d->b[i] offset:0 atIndex:j]
#define BARRIER() [e memoryBarrierWithScope:MTLBarrierScopeBuffers]
int gpu_decode(nm_ctx *c,nm21_split_params p,uint32_t baseline,uint32_t iters,double *ms) {
    @autoreleasepool {
        auto d=static_cast<Device *>(c->device);
        const int a=baseline ? V21 : p.L==1 ? REG : COOP;
        auto cb=[d->queue commandBuffer];
        Encoder e=[cb computeCommandEncoder];
        if (!e) return NM_ERROR;
        for (unsigned it=0;it<iters;++it) {
            if (it) BARRIER();
            BIND(X0,0); BIND(TK,1); BIND(TV,2); BIND(K0,3); BIND(V0,4);
            BIND(PAGE,5); BIND(PM,6); BIND(PL,7); BIND(ACC,8);
            [e setBytes:&p length:sizeof(p) atIndex:9];
            dispatch(e,d->ps->split[a][p.kv_mode],(a==COOP ? p.Hkv : p.Hq/p.hpt)*p.S);
            BARRIER();
            BIND(PM,0); BIND(PL,1); BIND(ACC,2); BIND(GATE,3); BIND(X1,4);
            [e setBytes:&p length:sizeof(p) atIndex:5];
            dispatch(e,d->ps->merge[a],baseline ? p.Hq/p.hpt : p.Hq*p.L);
        }
        return finish(e,cb,ms);
    }
}
static void head_pass(Device *d,Encoder e,nm_params p,bool legacy) {
    const bool coop=p.K>16;
    const unsigned stride=coop ? 32 : 8;
    for (unsigned r=0;r<p.K;r+=stride) {
        nm_params q=p;
        q.K=p.K-r<stride ? p.K-r : stride;
        unsigned width=q.K>4 ? 8 : q.K>2 ? 4 : q.K;
        PS tile=legacy ? d->ps->baseline : coop ? d->ps->coop32 : d->ps->wide[width];
        NSUInteger row=4*r;
        BIND(WEIGHT,0);
        [e setBuffer:d->b[X0+(LAYERS&1)] offset:row*p.H atIndex:1];
        [e setBuffer:d->b[COUNTS] offset:row atIndex:2];
        [e setBuffer:d->b[IDS] offset:row*64 atIndex:3];
        [e setBuffer:d->b[SUMMARY] offset:16*r*p.T atIndex:4];
        [e setBuffer:d->b[LOGITS] offset:row*64 atIndex:5];
        [e setBytes:&q length:sizeof(q) atIndex:6];
        dispatch(e,tile,p.T);
        BARRIER();
        [e setBuffer:d->b[SUMMARY] offset:16*r*p.T atIndex:0];
        [e setBuffer:d->b[COUNTS] offset:row atIndex:1];
        [e setBuffer:d->b[LOGITS] offset:row*64 atIndex:2];
        [e setBuffer:d->b[LP] offset:row*64 atIndex:3];
        [e setBuffer:d->b[NF] offset:row atIndex:4];
        [e setBytes:&q length:sizeof(q) atIndex:5];
        dispatch(e,d->ps->reduce[legacy ? 0 : coop ? 2 : 1],q.K,1);
    }
}
int gpu_score(nm_ctx *c,nm3b_params p,nm_params head,uint32_t legacy,double *ms,nm_poll poll,void *cookie) {
    @autoreleasepool {
        auto d=static_cast<Device *>(c->device);
        const int a=!legacy, dim=p.D==128;
        const bool use_k1=!legacy && p.K==1u;
        unsigned groups=use_k1
            ? p.Hkv*((p.S+3u)/4u)
            : ((p.K+p.chunk_w-1)/p.chunk_w)*p.Hkv*p.S;
        // A cancellable request submits one layer at a time. No callback
        // runs while a command still owns the shared scratch.
        for (unsigned l=0;l<LAYERS;) {
            auto cb=[d->queue commandBuffer];
            Encoder e=[cb computeCommandEncoder];
            if (!e) return NM_ERROR;
            do {
                const int bank=l&1;
                BIND(X0+bank,0); BIND(K0+2*bank,1); BIND(V0+2*bank,2); BIND(PAGE,3);
                BIND(PM,4); BIND(PL,5); BIND(ACC,6);
                [e setBytes:&p length:sizeof(p) atIndex:7];
                dispatch(e,use_k1 ? d->ps->prefix_k1[dim] : d->ps->prefix[a][dim],groups,use_k1 ? 128u : 256u);
                BARRIER();
                BIND(PM,0); BIND(PL,1); BIND(ACC,2); BIND(X0+bank,3); BIND(GATE,4);
                BIND(TK,5); BIND(TV,6); BIND(OFFSET,7); BIND(LENGTH,8); BIND(X1-bank,9);
                [e setBytes:&p length:sizeof(p) atIndex:10];
                dispatch(e,d->ps->tail[a][dim],p.K*p.Hq);
                BARRIER();
                ++l;
            } while (!poll && l<LAYERS);
            if (l==LAYERS) head_pass(d,e,head,legacy);
            if (finish(e,cb,ms)) return NM_ERROR;
            if (poll && poll(cookie,l)) return NM_STOP;
        }
        return NM_OK;
    }
}
