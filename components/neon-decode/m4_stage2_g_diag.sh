#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Sealed M4 diagnostic + parity isolation + 20-case timing for Stage 2 Recipe G.
# The primary, timed and qualifying runs use the default release build, whose Metal bridge
# ignores the NEON_QWEN35_* tuning variables. The diagnostic probes run a separate
# metal-tuning-env build from its own target directory (target/probe), never the primary.
# On exit: check_no_home_paths.py on the record folder, then the copy to OUT_DIR.
set -euo pipefail
unset CDPATH CARGO_ENCODED_RUSTFLAGS CARGO_PROFILE_RELEASE_OPT_LEVEL CARGO_PROFILE_RELEASE_STRIP
cd "$(dirname "$0")"
source ./record_paths.sh
[[ $(uname -s) == Darwin && $(uname -m) == arm64 ]]
: "${TMPDIR:?need private temp directory}" "${NEON_QWEN35_GGUF:?need pinned GGUF}"
[[ -r $NEON_QWEN35_GGUF ]]
export CARGO_TARGET_DIR="$PWD/target" CARGO_INCREMENTAL=0 CARGO_NET_OFFLINE=true
export CARGO_BUILD_JOBS=4 RUST_TEST_THREADS=1 RAYON_NUM_THREADS=2 LC_ALL=C
export RUSTFLAGS="--remap-path-prefix=$PWD=/src --remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=/cargo --remap-path-prefix=$HOME=/builder"
if (( $# > 1 )) || [[ $# == 1 && ${1:-} != --bisect-builtin01 ]]; then
    echo "usage: $0 [--bisect-builtin01]" >&2; exit 2
fi
report=target/evidence
mkdir -p "$report"
record_paths_init "$report"
rm -f "$report"/bisect/{prefix,primary,smalltile,wide_d,metal_gather,serial_attn,safe}.jsonl
rm -f "$report"/bisect/{probe-identity.json,probe-build.txt}
rm -f "$report"/{smoke.json,s3.json,pins.json,s4.jsonl,timed.jsonl,diag.jsonl,builtin01-matrix.log,diag-run.log,g-build.stderr.log,g-build-errors.txt}
rm -f "$report"/{primary-identity.json,probe-build.stderr.log,probe-build-errors.txt}
collect() {
    local status=$?
    # A record folder that names a home directory is never copied out, pass or fail.
    if ! check_record_folder "$report"; then
        echo "FAIL: a record names a home directory (findings above); not copied to OUT_DIR" >&2
        exit 1
    fi
    if [[ -n ${OUT_DIR:-} ]]; then
        mkdir -p "$OUT_DIR"
        if [[ ! $OUT_DIR -ef $report ]]; then cp -R "$report/." "$OUT_DIR/"; fi
    fi
    exit "$status"
}
trap collect EXIT

# features_of FILE: the `features` of the identity a binary reports (`observe`, no model).
features_of() { jq -r '.features' "$1"; }
# has_tuning_env FILE: the identity names the metal-tuning-env feature.
has_tuning_env() { jq -e '.features | split(",") | map(select(. == "metal-tuning-env")) | length == 1' "$1" >/dev/null; }

run_diag() {
    echo "[STEP 1] PACKAGE.sha256 & external Cargo.lock"
    shasum -a 256 -c PACKAGE.sha256 > "$report/package-check.log"
    awk '/^\[\[package\]\]$/ { if (external) printf "%s", block; block=""; external=0 }
         /^source = / { external=1 } { block=block $0 "\n" }
         END { if (external) printf "%s", block }' Cargo.lock > "$report/external.lock"
    [[ $(shasum -a 256 "$report/external.lock" | awk '{print $1}') == a12a1907662f5bee8ab643f8783991fedc993ead2d63657456dc4f5f9a7b679d ]]
    features=mini,lean,keepsake,room-turn,metal,qwen35
    { rustc -Vv; cargo -V; shasum -a 256 Cargo.lock deny.toml PACKAGE.sha256; echo "features=$features"; echo "RUSTFLAGS=$RUSTFLAGS"; } | redact_paths | tee "$report/build.txt"

    echo "[STEP 2] C11 oracle check"
    cc -std=c11 -Wall -Wextra -Werror -pedantic -O2 -ffp-contract=off metal/qwen35_cpu_oracle.c metal/qwen35_oracle_test.c -lm -o target/q35-check
    target/q35-check | tee "$report/q35-c11.log"
    cc -std=c11 -Wall -Wextra -Werror -pedantic -O2 -ffp-contract=off metal/qwen35_cpu_oracle.c metal/qwen35_parity_test.c -lm -o target/q35-parity
    target/q35-parity | tee "$report/q35-parity.log"

    echo "[STEP 3] Release cargo build (neon-decode + s7_g)"
    export NEON_QWEN35_EMBED_METALLIB=0
    unset NEON_QWEN35_METALLIB
    local build_status=0
    cargo build --frozen --offline --release --no-default-features --features "$features" --bin neon-decode --example s7_g \
        --message-format=json-render-diagnostics > target/g-build.jsonl 2> target/g-build.stderr.raw || build_status=$?
    redact_paths < target/g-build.stderr.raw > "$report/g-build.stderr.log"
    if (( build_status != 0 )); then
        echo "FAIL: cargo build exited non-zero" >&2
        cat "$report/g-build.stderr.log" >&2 || true
        jq -r 'select(.reason=="compiler-message") | .message.rendered // empty' target/g-build.jsonl 2>/dev/null | redact_paths | tee "$report/g-build-errors.txt" >&2 || true
        exit 1
    fi
    z=target/release/neon-decode
    bytes=$(wc -c < "$z" | tr -d ' ')
    { echo "z_bytes=$bytes"; shasum -a 256 "$z" target/release/examples/s7_g; } | tee -a "$report/build.txt"
    libdir=$(jq -r 'select(.reason=="build-script-executed" and (.package_id|contains("neon-decode-qwen35-gguf")))|.out_dir' target/g-build.jsonl | tail -1)
    [[ -n $libdir ]]
    lib=target/release/qwen35_metal.metallib
    cp "$libdir/qwen35_metal.metallib" "$lib"
    if [[ $(head -c 4 "$lib") == MTLB ]]; then
        echo 'metal_payload=precompiled (runtime math mode does not apply)' | tee -a "$report/build.txt"
    else
        echo 'metal_payload=source (default fast, local safe Q8 quantization)' | tee -a "$report/build.txt"
    fi
    { echo "metallib_bytes=$(wc -c < "$lib")"; shasum -a 256 "$lib"; otool -L "$z"; } | redact_paths | tee -a "$report/build.txt"
    if (( bytes > 2500000 )); then echo 'FAIL Darwin z > 2,500,000 B' >&2; exit 1; fi
    # Ask the binary: the primary is a default build, whose Metal bridge ignores the tuning variables.
    printf '%s\n' '{"pages":8}' > target/identity-config.json
    "$z" observe target/identity-config.json > "$report/primary-identity.json"
    if has_tuning_env "$report/primary-identity.json"; then
        echo "FAIL: the primary binary is a metal-tuning-env build (features=$(features_of "$report/primary-identity.json"))" >&2
        exit 1
    fi
    echo "primary_features=$(features_of "$report/primary-identity.json")" | tee -a "$report/build.txt"

    export NEON_QWEN35_METALLIB="$PWD/target/release/qwen35_metal.metallib"

    echo "[STEP 4] Pinned primary configuration (no mode selection)"
    unset NEON_S7_ONLY_CASE NEON_S7_WORKER NEON_QWEN35_PREFILL_MV NEON_QWEN35_GEMM_F32 NEON_QWEN35_MATH_MODE
    unset NEON_QWEN35_WIDE_D NEON_QWEN35_SCALAR_TILE NEON_QWEN35_SERIAL_ATTN NEON_QWEN35_METAL_GATHER
    local exe=target/release/examples/s7_g
    if [[ ${1:-} == --bisect-builtin01 ]]; then
        "$exe" --bisect-builtin01 2>&1 | redact_paths | tee "$report/builtin01-matrix.log"
        return
    fi
    echo "Full 20-case strict S4; timed pass only if S4 passes"
    local status=0
    "$exe" 2>&1 | redact_paths | tee "$report/smoke.log" || status=$?
    if [[ $status -ne 0 && ${NEON_QWEN35_PROBES:-0} == 1 && -s $report/s4.jsonl ]]; then
        # Never let a prefix result replace the full-suite exit code.
        echo "[STEP 5] Diagnostic only: position 17 on a fresh prefix" | tee "$report/builtin01-matrix.log"
        # The probes set tuning variables, which only a metal-tuning-env build reads. Build one in
        # its own target directory; it never serves a timed or qualifying run.
        echo "[STEP 5a] Probe build (features $features,metal-tuning-env) in target/probe" | tee -a "$report/builtin01-matrix.log"
        local probe_dir=$PWD/target/probe probe_status=0
        mkdir -p "$probe_dir"
        CARGO_TARGET_DIR="$probe_dir" cargo build --frozen --offline --release --no-default-features \
            --features "$features,metal-tuning-env" --bin neon-decode \
            --message-format=json-render-diagnostics > target/probe-build.jsonl 2> target/probe-build.stderr.raw || probe_status=$?
        redact_paths < target/probe-build.stderr.raw > "$report/probe-build.stderr.log"
        if (( probe_status != 0 )); then
            echo "FAIL: the metal-tuning-env probe build exited non-zero; no probe ran" >&2
            cat "$report/probe-build.stderr.log" >&2 || true
            jq -r 'select(.reason=="compiler-message") | .message.rendered // empty' target/probe-build.jsonl 2>/dev/null | redact_paths | tee "$report/probe-build-errors.txt" >&2 || true
            exit 1
        fi
        local probe=$probe_dir/release/neon-decode probe_lib=$probe_dir/release/qwen35_metal.metallib probe_libdir
        probe_libdir=$(jq -r 'select(.reason=="build-script-executed" and (.package_id|contains("neon-decode-qwen35-gguf")))|.out_dir' target/probe-build.jsonl | tail -1)
        [[ -n $probe_libdir ]]
        cp "$probe_libdir/qwen35_metal.metallib" "$probe_lib"
        mkdir -p "$report/bisect"
        "$probe" observe target/identity-config.json > "$report/bisect/probe-identity.json"
        if ! has_tuning_env "$report/bisect/probe-identity.json"; then
            echo "FAIL: the probe binary's features ($(features_of "$report/bisect/probe-identity.json")) do not contain metal-tuning-env: every probe would repeat the primary run" >&2
            exit 1
        fi
        {
            echo "role=diagnostic probe binary (metal-tuning-env build; never timed, never qualifying)"
            echo "probe_features=$(features_of "$report/bisect/probe-identity.json")"
            echo "probe_bytes=$(wc -c < "$probe" | tr -d ' ')"
            digest_by_name "$probe"
            echo "probe_metallib_bytes=$(wc -c < "$probe_lib" | tr -d ' ')"
            digest_by_name "$probe_lib"
        } | redact_paths | tee "$report/bisect/probe-build.txt" | tee -a "$report/builtin01-matrix.log"
        local spec label option rc
        for spec in primary:NEON_QWEN35_SCALAR_TILE=0 \
                    smalltile:NEON_QWEN35_SCALAR_TILE=1 \
                    wide_d:NEON_QWEN35_WIDE_D=1 \
                    metal_gather:NEON_QWEN35_METAL_GATHER=1 \
                    serial_attn:NEON_QWEN35_SERIAL_ATTN=1 \
                    safe:NEON_QWEN35_MATH_MODE=safe; do
            label=${spec%%:*}
            option=${spec#*:}
            rm -f "$report/bisect/prefix.jsonl"
            echo "--- $label ($option, probe binary) ---" | tee -a "$report/builtin01-matrix.log"
            rc=0
            env "NEON_S7_WORKER=$probe" "NEON_QWEN35_METALLIB=$probe_lib" "$option" "$exe" --bisect-builtin01 2>&1 \
                | redact_paths | tee -a "$report/builtin01-matrix.log" || rc=$?
            echo "mode=$label rc=$rc" | tee -a "$report/builtin01-matrix.log"
            if [[ -f $report/bisect/prefix.jsonl ]]; then
                mv "$report/bisect/prefix.jsonl" "$report/bisect/$label.jsonl"
            fi
        done
    fi
    return "$status"
}

run_diag "$@" 2>&1 | redact_paths | tee "$report/diag-run.log"
