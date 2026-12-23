#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Sourced on the *test* side only. No downloads, no link to the worker.
# LLAMA_CPP may name the checkout or a binary directory. If headers and a
# shared library are present, also compare entire F32 logit rows.
prepare_oracle() {
    if [[ -n ${NEON_LLAMA_LOGITS:-} ]]; then
        [[ -x $NEON_LLAMA_LOGITS ]] || return 1
        return 0
    fi
    local root=${LLAMA_CPP:-} inc lib tool suffix output
    if [[ -z $root ]]; then
        tool=$(command -v llama-completion || command -v llama-cli || command -v llama-tokenize || true)
        if [[ -z $tool ]]; then return 0; fi
        root=$(dirname "$tool")
    fi
    root=$(cd "$root" && pwd -P) || return 1
    suffix=so; if [[ $(uname -s) == Darwin ]]; then suffix=dylib; fi
    output=$PWD/target/oracle-logits
    mkdir -p "$PWD/target"
    for inc in "$root" "$root/.." "$root/../.."; do
        [[ -f $inc/include/llama.h ]] || continue
        for lib in "$inc/build/bin" "$inc/lib" "$root" "$root/bin"; do
            [[ -f $lib/libllama.$suffix ]] || continue
            local flag=''
            if grep -q 'llama_batch_ext_init' "$inc/include/llama.h"; then flag=-DNEON_BATCH_EXT; fi
            "${CXX:-c++}" -std=c++17 $flag -I"$inc/include" -I"$inc/ggml/include" \
              oracle/llama_logits.cpp -L"$lib" -Wl,-rpath,"$lib" -lllama -o "$output"
            export NEON_LLAMA_LOGITS=$output
            return 0
        done
    done
    echo 'No libllama headers + shared library pair; checking available llama CLI tools only.' >&2
}
