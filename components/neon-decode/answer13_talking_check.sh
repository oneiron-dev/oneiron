#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Offline Linux/Darwin full test + live Unix-socket wire-byte recorder for
# Engine Design Seat Answer 13 (every final carries message for text_json and
# chat_json; live 3-byte UTF-8 split holding with 0 U+FFFD; stream:false parity).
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

report="${OUT_DIR:-$CARGO_TARGET_DIR/evidence-a13}"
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

# 1. Verify PACKAGE.sha256 (if present) and Cargo.lock external-stanza parity (0 new crates).
if [[ -f PACKAGE.sha256 ]]; then
    digest -c PACKAGE.sha256 > "$report/package-check.log"
fi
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

if command -v cargo-deny >/dev/null 2>&1; then
    cargo deny --offline --locked check licenses bans sources 2>&1 | redact_paths | tee "$report/deny.log"
fi

# 2. Full Rust test matrix (matches answer10_check.sh matrix + Answer 13 wire/UTF-8 tests).
export NEON_QWEN35_EMBED_METALLIB=1
cargo test --frozen --offline --workspace 2>&1 | redact_paths | tee "$report/workspace.log"
if [[ $(uname -s) == Linux ]]; then all=(--workspace); else all=(-p neon-decode); fi
cargo test --frozen --offline "${all[@]}" --all-features 2>&1 | redact_paths | tee "$report/all-features.log"
cargo test --frozen --offline -p neon-decode --features keepsake --test keepsake --test device_eval 2>&1 | redact_paths | tee "$report/keepsake-device.log"
cargo test --frozen --offline -p neon-decode --features qwen35 --test qwen35_wire --test device_eval 2>&1 | redact_paths | tee "$report/qwen35-device.log"
cargo test --frozen --offline -p neon-decode --features keepsake,qwen35 --test device_eval 2>&1 | redact_paths | tee "$report/co-residency-device.log"

# 3. Compact stripped release binary (<= 2,500,000 B) + wire recorder binary.
export NEON_QWEN35_EMBED_METALLIB=0
unset NEON_QWEN35_METALLIB
cargo build --frozen --offline --release --no-default-features --features "$features" \
    --bin neon-decode --example record_answer13_talking_wire

z="$CARGO_TARGET_DIR/release/neon-decode"
rec="$CARGO_TARGET_DIR/release/examples/record_answer13_talking_wire"
bytes=$(wc -c < "$z" | tr -d ' ')
{
    echo "z_bytes=$bytes"
    echo "recorder_bytes=$(wc -c < "$rec" | tr -d ' ')"
    digest_by_name "$z" "$rec"
} | redact_paths | tee -a "$report/build.txt"
if (( bytes > 2500000 )); then
    echo "FAIL stripped neon-decode binary $bytes B > 2,500,000 B ceiling" >&2
    exit 1
fi

# 4. Record all 12 live AF_UNIX + SCM_RIGHTS Answer 13 wire exchanges and independently verify.
"$rec" "$z" "$report" 2>&1 | redact_paths | tee "$report/record-wire.log"
python3 -I verify_answer13_wire.py "$report" 2>&1 | redact_paths | tee "$report/verify_answer13_wire.log"
# 5. Hand-in check: no record in the folder names a home directory.
check_record_folder "$report"
echo "ANSWER13_TALKING_PASS z_bytes=$bytes"
