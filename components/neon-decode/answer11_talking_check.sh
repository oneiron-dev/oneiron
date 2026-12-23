#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Offline Linux/Darwin live Unix-socket wire-byte recorder for Engine Design
# Seat Answer 11 Section 3 (device-worker talking path: no-budget hello/stats,
# unloaded handle refusal, two co-resident handles, streamed text_json and
# chat_json generate, and mid-stream cancel).
# Last step: check_no_home_paths.py on the record folder (no record names a home directory).
set -euo pipefail
unset CDPATH CARGO_ENCODED_RUSTFLAGS CARGO_PROFILE_RELEASE_OPT_LEVEL CARGO_PROFILE_RELEASE_STRIP
cd "$(dirname "$0")"
source ./record_paths.sh

export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}"
export CARGO_INCREMENTAL=0
export CARGO_NET_OFFLINE=true
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-4}"
export RUST_TEST_THREADS=1
export RAYON_NUM_THREADS=2
export LC_ALL=C
export RUSTFLAGS="--remap-path-prefix=$PWD=/src --remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=/cargo --remap-path-prefix=$HOME=/builder"

report="${OUT_DIR:-$CARGO_TARGET_DIR/evidence-a11}"
mkdir -p "$report"
record_paths_init "$report"

case $(uname -s) in
    Darwin)
        digest() { shasum -a 256 "$@"; }
        features=mini,lean,keepsake,room-turn,metal,qwen35
        ;;
    Linux)
        digest() { sha256sum "$@"; }
        features=mini,lean,keepsake,room-turn,qwen35
        ;;
    *)
        echo 'Expected Linux or Darwin' >&2
        exit 1
        ;;
esac

# Verify Cargo.lock external-stanza parity (0 new crates vs locked 0c1ef244).
awk '/^\[\[package\]\]$/ { if (external) printf "%s", block; block=""; external=0 }
     /^source = / { external=1 } { block=block $0 "\n" }
     END { if (external) printf "%s", block }' Cargo.lock > "$report/external.lock"
ext_hash=$(digest "$report/external.lock" | awk '{print $1}')
echo "external_lock_sha256=$ext_hash"
[[ $ext_hash == a12a1907662f5bee8ab643f8783991fedc993ead2d63657456dc4f5f9a7b679d ]]

{
    uname_without_host
    rustc -Vv
    cargo -V
    digest Cargo.lock deny.toml
    echo "features=$features"
    echo "RUSTFLAGS=$RUSTFLAGS"
} | redact_paths | tee "$report/build.txt"

export NEON_QWEN35_EMBED_METALLIB=0
unset NEON_QWEN35_METALLIB
cargo build --frozen --offline --release --no-default-features --features "$features" \
    --bin neon-decode --example record_answer11_talking_wire

z="$CARGO_TARGET_DIR/release/neon-decode"
rec="$CARGO_TARGET_DIR/release/examples/record_answer11_talking_wire"
bytes=$(wc -c < "$z" | tr -d ' ')
{
    echo "z_bytes=$bytes"
    echo "recorder_bytes=$(wc -c < "$rec" | tr -d ' ')"
    digest_by_name "$z" "$rec"
} | redact_paths | tee -a "$report/build.txt"

"$rec" "$z" "$report" 2>&1 | redact_paths | tee "$report/record-wire.log"
# Hand-in check: no record in the folder names a home directory.
check_record_folder "$report"
echo "ANSWER11_TALKING_PASS z_bytes=$bytes"
