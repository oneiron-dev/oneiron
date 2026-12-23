// SPDX-License-Identifier: Apache-2.0
// Optional test-only CPU comparator. Never linked into the worker. Print
// raw F32 logits for each synthetic input ID, one decode at a time.
#include <llama.h>
#include <cstdio>
#include <cstdlib>
#include <unistd.h>
int main(int argc, char **argv) {
    if (argc < 3) return 2;
    FILE *out = fdopen(dup(STDOUT_FILENO), "wb");
    if (!out || dup2(STDERR_FILENO, STDOUT_FILENO) < 0) return 3;
    llama_backend_init();
    auto mp = llama_model_default_params();
    mp.n_gpu_layers = 0;
    auto model = llama_model_load_from_file(argv[1], mp);
    if (!model) return 4;
    auto cp = llama_context_default_params();
    cp.n_threads = cp.n_threads_batch = 1;
    cp.n_ctx = 512;
    cp.type_k = cp.type_v = GGML_TYPE_F32;
    cp.flash_attn_type = LLAMA_FLASH_ATTN_TYPE_DISABLED;
    auto ctx = llama_init_from_model(model, cp);
    if (!ctx) return 5;
    size_t n = llama_vocab_n_tokens(llama_model_get_vocab(model));
#ifdef NEON_BATCH_EXT
    auto batch = llama_batch_ext_init(ctx);
    if (!batch) return 6;
#endif
    for (int i = 2; i < argc; ++i) {
        llama_token token = std::atoi(argv[i]);
#ifdef NEON_BATCH_EXT
        llama_batch_ext_clear(batch);
        llama_pos pos = i - 2;
        int k = llama_batch_ext_add_token(batch, 0, token);
        if (k < 0 || !llama_batch_ext_set_pos(batch, k, &pos) ||
            !llama_batch_ext_set_output_logits(batch, k, true) ||
            llama_process(ctx, LLAMA_PROCESS_TYPE_DECODE, batch)) return 7;
#else
        if (llama_decode(ctx, llama_batch_get_one(&token, 1))) return 7;
#endif
        auto row = llama_get_logits_ith(ctx, 0);
        if (!row || fwrite(row, sizeof(float), n, out) != n) return 8;
    }
#ifdef NEON_BATCH_EXT
    llama_batch_ext_free(batch);
#endif
    llama_free(ctx);
    llama_model_free(model);
    llama_backend_free();
    return fclose(out) == 0 ? 0 : 9;
}
