#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Run on a Rust fleet host, not on the coordinator. Needs an offline Cargo cache.
# Last step: check_no_home_paths.py on the record folder (no record names a home directory).
set -euo pipefail
unset CDPATH CARGO_ENCODED_RUSTFLAGS CARGO_PROFILE_RELEASE_OPT_LEVEL CARGO_PROFILE_RELEASE_STRIP
cd "$(dirname "$0")"
source ./record_paths.sh
export CARGO_TARGET_DIR="$PWD/target" CARGO_INCREMENTAL=0 CARGO_NET_OFFLINE=true
export CARGO_BUILD_JOBS=4 RUST_TEST_THREADS=1 RAYON_NUM_THREADS=2 LC_ALL=C
export RUSTFLAGS="--remap-path-prefix=$PWD=/src --remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=/cargo --remap-path-prefix=$HOME=/builder"
report=target/evidence
mkdir -p "$report"
record_paths_init "$report"
case $(uname -s) in
    Darwin) digest() { shasum -a 256 "$@"; }; features=mini,lean,keepsake,room-turn,metal,qwen35 ;;
    Linux) digest() { sha256sum "$@"; }; features=mini,lean,keepsake,room-turn,qwen35 ;;
    *) echo 'Expected Linux or Darwin' >&2; exit 1 ;;
esac
digest -c PACKAGE.sha256 > "$report/package-check.log"
awk '/^\[\[package\]\]$/ { if (external) printf "%s", block; block=""; external=0 }
     /^source = / { external=1 } { block=block $0 "\n" }
     END { if (external) printf "%s", block }' Cargo.lock > "$report/external.lock"
[[ $(digest "$report/external.lock" | awk '{print $1}') == a12a1907662f5bee8ab643f8783991fedc993ead2d63657456dc4f5f9a7b679d ]]
{ rustc -Vv; cargo -V; digest Cargo.lock deny.toml PACKAGE.sha256; echo "features=$features"; echo "RUSTFLAGS=$RUSTFLAGS"; } | redact_paths | tee "$report/build.txt"
cc -std=c11 -Wall -Wextra -Werror -pedantic -O2 -ffp-contract=off metal/qwen35_cpu_oracle.c metal/qwen35_oracle_test.c -lm -o target/q35-check
target/q35-check | tee "$report/q35-c11.log"
cc -std=c11 -Wall -Wextra -Werror -pedantic -O2 -ffp-contract=off metal/qwen35_cpu_oracle.c metal/qwen35_parity_test.c -lm -o target/q35-parity
target/q35-parity | tee "$report/q35-parity.log"
# Test executables run from arbitrary target subdirectories. Embed their library.
export NEON_QWEN35_EMBED_METALLIB=1
cargo test --frozen --offline --workspace 2>&1 | redact_paths | tee "$report/workspace.log"
# As in Stage 1.1, keep the Metal member live on Darwin (not cpu-oracle).
if [[ $(uname -s) == Linux ]]; then all=(--workspace); else all=(-p neon-decode); fi
cargo test --frozen --offline "${all[@]}" --all-features 2>&1 | redact_paths | tee "$report/all-features.log"
cargo test --frozen --offline -p neon-decode --features keepsake --test keepsake 2>&1 | redact_paths | tee "$report/keepsake.log"
cargo test --frozen --offline -p neon-decode --features qwen35 --test qwen35_wire 2>&1 | redact_paths | tee "$report/q35-wire.log"
if [[ -n ${NEON_QWEN35_GGUF:-} ]]; then
    cargo test --frozen --offline -p neon-decode --features qwen35 --test qwen35_wire real_gguf_prompt_gate -- --ignored --exact --nocapture 2>&1 | redact_paths | tee "$report/prompts.log"
fi
# Ship a separately hashed, precompiled metallib next to z; count both.
export NEON_QWEN35_EMBED_METALLIB=0
unset NEON_QWEN35_METALLIB
cargo build --frozen --offline --release --no-default-features --features "$features" --bin neon-decode --example s7_g \
    --message-format=json-render-diagnostics > target/g-build.jsonl
z=target/release/neon-decode
bytes=$(wc -c < "$z" | tr -d ' ')
{ echo "z_bytes=$bytes"; digest "$z" target/release/examples/s7_g; } | tee -a "$report/build.txt"
if [[ $(uname -s) == Darwin ]]; then
    libdir=$(jq -r 'select(.reason=="build-script-executed" and (.package_id|contains("neon-decode-qwen35-gguf")))|.out_dir' target/g-build.jsonl | tail -1)
    [[ -n $libdir ]]
    lib=target/release/qwen35_metal.metallib
    cp "$libdir/qwen35_metal.metallib" "$lib"
    { echo "metallib_bytes=$(wc -c < "$lib")"; digest "$lib"; otool -L "$z"; } | redact_paths | tee -a "$report/build.txt"
    if (( bytes > 2500000 )); then echo 'FAIL Darwin z > 2,500,000 B' >&2; exit 1; fi
fi
# Hand-in check: no record in the folder names a home directory.
check_record_folder "$report"
