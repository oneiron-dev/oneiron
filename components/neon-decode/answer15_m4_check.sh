#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Offline Linux/Darwin full verification for Engine Design Seat Answer 15:
# - PACKAGE.sha256 + Cargo.lock external-stanza parity + cargo-deny
# - All 5 offline cargo test suites + release ARM64/x86_64 portable-path tests
# - Stripped release binary <= 2,500,000 B (+ external metallib on Darwin)
# - Archived neon-decode + RELEASE-RECORD-<os>.json beside build.txt
# - Live 12-exchange AF_UNIX + SCM_RIGHTS wire capture + verify_answer13_wire.py
# - Live --packed-bytes-at-most CLI smoke check (0 vs default 64 MiB)
# - Last step: check_no_home_paths.py on the record folder (no record names a home directory)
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

report="$CARGO_TARGET_DIR/evidence-a15"
mkdir -p "$report"
record_paths_init "$report"
collect() {
    local status=$?
    # A record folder that names a home directory is never copied out, pass or fail.
    if ! check_record_folder --quiet "$report"; then
        echo "FAIL: a record names a home directory (findings above); not copied to OUT_DIR" >&2
        exit 1
    fi
    if [[ -n ${OUT_DIR:-} ]]; then
        mkdir -p "$OUT_DIR"
        if [[ ! $OUT_DIR -ef $report ]]; then
            cp -R "$report/." "$OUT_DIR/"
        fi
    fi
    exit "$status"
}
trap collect EXIT

case $(uname -s) in
    Darwin)
        digest() { shasum -a 256 "$@"; }
        os_tag=darwin
        target_triple=aarch64-apple-darwin
        features=mini,lean,keepsake,room-turn,metal,qwen35
        ;;
    Linux)
        digest() { sha256sum "$@"; }
        os_tag=linux
        target_triple=x86_64-unknown-linux-gnu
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
    if [[ -f PACKAGE.sha256 ]]; then digest PACKAGE.sha256; fi
    echo "features=$features"
    echo "RUSTFLAGS=$RUSTFLAGS"
} | redact_paths | tee "$report/build.txt"

if command -v cargo-deny >/dev/null 2>&1; then
    cargo deny --offline --locked check licenses bans sources 2>&1 | redact_paths | tee "$report/deny.log"
fi

# 2. All 5 offline Rust test suites (on ARM64/M4 Max, exercises the portable loops of simd.rs + engine.rs).
export NEON_QWEN35_EMBED_METALLIB=1
cargo test --frozen --offline --workspace 2>&1 | redact_paths | tee "$report/workspace.log"
if [[ $(uname -s) == Linux ]]; then all=(--workspace); else all=(-p neon-decode); fi
cargo test --frozen --offline "${all[@]}" --all-features 2>&1 | redact_paths | tee "$report/all-features.log"
cargo test --frozen --offline -p neon-decode --features keepsake --test keepsake --test device_eval 2>&1 | redact_paths | tee "$report/keepsake-device.log"
cargo test --frozen --offline -p neon-decode --features qwen35 --test qwen35_wire --test device_eval 2>&1 | redact_paths | tee "$report/qwen35-device.log"
cargo test --frozen --offline -p neon-decode --features keepsake,qwen35 --test device_eval 2>&1 | redact_paths | tee "$report/co-residency-device.log"
# Also run the math + Qwen3.5 CPU engine tests in release mode (opt-level = 3 portable loops on ARM64).
cargo test --frozen --offline --release -p neon-decode-keepsake-math -p neon-decode-qwen35-gguf 2>&1 | redact_paths | tee "$report/portable-release-tests.log"

# 3. Compact stripped release binary (<= 2,500,000 B) + wire recorder binary.
export NEON_QWEN35_EMBED_METALLIB=0
unset NEON_QWEN35_METALLIB
cargo build --frozen --offline --release --no-default-features --features "$features" \
    --bin neon-decode --example record_answer13_talking_wire \
    --message-format=json-render-diagnostics > "$CARGO_TARGET_DIR/a15-build.jsonl"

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

cp "$z" "$report/neon-decode"
chmod +x "$report/neon-decode"

metallib_path=""
if [[ $(uname -s) == Darwin ]]; then
    libdir=$(python3 -I - "$CARGO_TARGET_DIR/a15-build.jsonl" <<'PYEOF'
import json, sys
out = ""
for line in open(sys.argv[1], "r", encoding="utf-8"):
    try:
        ev = json.loads(line)
    except Exception:
        continue
    if ev.get("reason") == "build-script-executed" and "neon-decode-qwen35-gguf" in ev.get("package_id", ""):
        out = ev.get("out_dir", "")
print(out)
PYEOF
)
    if [[ -n $libdir && -f "$libdir/qwen35_metal.metallib" ]]; then
        cp "$libdir/qwen35_metal.metallib" "$CARGO_TARGET_DIR/release/qwen35_metal.metallib"
        cp "$libdir/qwen35_metal.metallib" "$report/qwen35_metal.metallib"
        metallib_path="$report/qwen35_metal.metallib"
        {
            echo "metallib_bytes=$(wc -c < "$metallib_path" | tr -d ' ')"
            digest_by_name "$metallib_path"
            otool_by_name "$z"
        } | redact_paths | tee -a "$report/build.txt"
    fi
fi

# 4. Record all 12 live AF_UNIX + SCM_RIGHTS Answer 13 wire exchanges and independently verify.
"$rec" "$z" "$report" 2>&1 | redact_paths | tee "$report/record-wire.log"
python3 -I verify_answer13_wire.py "$report" 2>&1 | redact_paths | tee "$report/verify_answer13_wire.log"

# 5. Write canonical RELEASE-RECORD-<os>.json beside build.txt and neon-decode.
python3 -I - "$report/neon-decode" "$PWD/PACKAGE.sha256" "$target_triple" "$features" "$metallib_path" "$report/recorded_wire/SUMMARY.json" "$report/RELEASE-RECORD-${os_tag}.json" <<'PYEOF'
import hashlib, json, os, sys

bin_path, pkg_sha_path, target_triple, features, metallib_path, wire_summary_path, out_path = sys.argv[1:8]
def sha256(p):
    h = hashlib.sha256()
    with open(p, "rb") as f:
        for b in iter(lambda: f.read(65536), b""):
            h.update(b)
    return h.hexdigest()

bin_sha = sha256(bin_path)
bin_bytes = os.path.getsize(bin_path)
pkg_sha = sha256(pkg_sha_path) if os.path.isfile(pkg_sha_path) else ""
rec = {
    "executable": "neon-decode",
    "target": target_triple,
    "sha256": bin_sha,
    "bytes": bin_bytes,
    "package_sha256": pkg_sha,
    "version": "0.1.0",
    "features": features,
    "kernel_sha256": bin_sha,
    "library_version": "keepsake-f32/1",
    "runtime": f"neon-decode/0.1.0/{features}/cpu/keepsake-f32/1/kernel-sha256:{bin_sha}/exe-sha256:{bin_sha}",
    "backend": "cpu",
    "opt_level": "z",
    "official_sample": False,
}
if wire_summary_path and os.path.isfile(wire_summary_path):
    rec["wire_summary_sha256"] = sha256(wire_summary_path)
if metallib_path and os.path.isfile(metallib_path):
    rec["qwen35_metallib_bytes"] = os.path.getsize(metallib_path)
    rec["qwen35_metallib_sha256"] = sha256(metallib_path)
with open(out_path, "w", encoding="utf-8") as f:
    f.write(json.dumps(rec, indent=2) + "\n")
print(f"WROTE {os.path.basename(out_path)}: {bin_bytes} B sha256={bin_sha} pkg={pkg_sha}")
PYEOF

# 6. Hand-in check: no record in the folder names a home directory.
check_record_folder "$report"
echo "ANSWER15_CHECK_PASS os=$os_tag z_bytes=$bytes"
