#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Offline Linux/Darwin verification for Engine Design Seat Answer 18 (the four non-index items):
# - PACKAGE.sha256 + Cargo.lock external-stanza parity + cargo-deny
# - Darwin first: the Qwen3.5 Metal startup parity check alone, with its measured numbers
# - All offline cargo test suites of Answer 15, plus the `metal-tuning-env` build of the Qwen3.5
#   crate and the identity taint of that feature
# - Stripped release binary <= 2,500,000 B (+ external metallib on Darwin)
# - `observe` and `observe --execution` on a model above the 64 MiB packing limit: the pins are
#   byte-identical with and without the option, and `execution` says how the model runs
# - Darwin: `self-check-metal` of the release binary (keepsake bridge: device, Apple GPU family,
#   bit-exact startup check)
# - Live 12-exchange AF_UNIX + SCM_RIGHTS wire capture + verify_answer13_wire.py
# - RELEASE-RECORD-<os>.json
# - Last step: check_no_home_paths.py on the record folder (no record names a home directory)
set -euo pipefail
unset CDPATH CARGO_ENCODED_RUSTFLAGS CARGO_PROFILE_RELEASE_OPT_LEVEL CARGO_PROFILE_RELEASE_STRIP
# A release worker ignores these; the run must not depend on them either.
unset NEON_QWEN35_SCALAR_TILE NEON_QWEN35_WIDE_D NEON_QWEN35_METAL_GATHER NEON_QWEN35_SERIAL_ATTN
unset NEON_QWEN35_GEMM_F32 NEON_QWEN35_PREFILL_MV NEON_QWEN35_MATH_MODE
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

report="$CARGO_TARGET_DIR/evidence-a18"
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

export NEON_QWEN35_EMBED_METALLIB=1

# 2. Darwin, before anything else creates a Metal device: the Qwen3.5 startup parity check, alone,
#    so that its printed elapsed time is its own. Its line carries the device name, the Apple GPU
#    family, both measured maxima and both bounds. A chip that fails it stops the run here.
if [[ $os_tag == darwin ]]; then
    cargo test --frozen --offline -p neon-decode-qwen35-gguf --test tiny \
        metal_startup_check_passes_and_reports -- --exact --nocapture 2>&1 \
        | redact_paths | tee "$report/qwen35-metal-startup-check.log"
    # The one test must have run: a filter that matches nothing also exits 0.
    grep -q 'test result: ok. 1 passed;' "$report/qwen35-metal-startup-check.log"
fi

# 3. The offline Rust test suites of Answer 15 (on ARM64/M4 Max they exercise the portable loops of
#    simd.rs + engine.rs; on Darwin the workspace run drives the live keepsake bridge and its
#    bit-exact startup check, and the Qwen3.5 Metal tests).
cargo test --frozen --offline --workspace 2>&1 | redact_paths | tee "$report/workspace.log"
if [[ $(uname -s) == Linux ]]; then all=(--workspace); else all=(-p neon-decode); fi
cargo test --frozen --offline "${all[@]}" --all-features 2>&1 | redact_paths | tee "$report/all-features.log"
cargo test --frozen --offline -p neon-decode --features keepsake --test keepsake --test device_eval 2>&1 | redact_paths | tee "$report/keepsake-device.log"
cargo test --frozen --offline -p neon-decode --features qwen35 --test qwen35_wire --test device_eval 2>&1 | redact_paths | tee "$report/qwen35-device.log"
cargo test --frozen --offline -p neon-decode --features keepsake,qwen35 --test device_eval 2>&1 | redact_paths | tee "$report/co-residency-device.log"
# Also run the math + Qwen3.5 CPU engine tests in release mode (opt-level = 3 portable loops on ARM64).
cargo test --frozen --offline --release -p neon-decode-keepsake-math -p neon-decode-qwen35-gguf 2>&1 | redact_paths | tee "$report/portable-release-tests.log"
# Answer 18 point 5: the bridge built to read the seven tuning variables (a development build), and
# the identity of such a build, which names `metal-tuning-env` and so never equals release pins.
cargo test --frozen --offline -p neon-decode-qwen35-gguf --features metal-tuning-env 2>&1 | redact_paths | tee "$report/qwen35-metal-tuning-env.log"
cargo test --frozen --offline -p neon-decode --features qwen35,metal-tuning-env --lib 2>&1 | redact_paths | tee "$report/metal-tuning-env-identity.log"

# 4. Compact stripped release binary (<= 2,500,000 B), the wire recorder and the above-pack model maker.
export NEON_QWEN35_EMBED_METALLIB=0
unset NEON_QWEN35_METALLIB
cargo build --frozen --offline --release --no-default-features --features "$features" \
    --bin neon-decode --example record_answer13_talking_wire --example make_qwen35_above_pack \
    --message-format=json-render-diagnostics > "$CARGO_TARGET_DIR/a18-build.jsonl"

z="$CARGO_TARGET_DIR/release/neon-decode"
rec="$CARGO_TARGET_DIR/release/examples/record_answer13_talking_wire"
maker="$CARGO_TARGET_DIR/release/examples/make_qwen35_above_pack"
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
    libdir=$(python3 -I - "$CARGO_TARGET_DIR/a18-build.jsonl" <<'PYEOF'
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
    # Without the library beside it the release binary cannot make a Metal device.
    if [[ -z $metallib_path ]]; then
        echo "FAIL the Darwin build produced no qwen35_metal.metallib to ship beside neon-decode" >&2
        exit 1
    fi
fi

# 5. Answer 18 point 1 and 2 on the release binary: a Qwen3.5 model whose weights need more than
#    the default 64 MiB packing limit. The model is made outside the record folder (67.7 MiB).
model="$CARGO_TARGET_DIR/a18-qwen35-above-pack.gguf"
"$maker" "$model" 2>&1 | redact_paths | tee "$report/above-pack-model.log"
printf '%s\n' '{"pages":2,"input_encoding":"chat_json","model_fd":0,"renderer":"mini","tokenizer":"lean"}' > "$report/observe-config.json"
"$z" observe "$report/observe-config.json" < "$model" > "$report/observe-pins.json"
"$z" observe --execution "$report/observe-config.json" < "$model" > "$report/observe-execution.json"
"$z" --packed-bytes-at-most=536870912 observe --execution "$report/observe-config.json" < "$model" > "$report/observe-execution-raised-limit.json"
python3 -I - "$os_tag" "$report/observe-pins.json" "$report/observe-execution.json" "$report/observe-execution-raised-limit.json" <<'PYEOF' 2>&1 | redact_paths | tee "$report/observe-execution-check.log"
import json, sys

os_tag, pins_path, default_path, raised_path = sys.argv[1:5]
plain = open(pins_path, "rb").read()
pins = json.loads(plain)
assert "execution" not in pins and "identity" not in pins, "observe without --execution prints the pins alone"
for label, path, limit in (("default", default_path, 67108864), ("raised", raised_path, 536870912)):
    with_execution = json.loads(open(path, "rb").read())
    # Answer 28: `observe --execution` gains a third key, the index and exact-memory capabilities.
    assert list(with_execution) == ["identity", "execution", "capabilities"], list(with_execution)
    assert with_execution["identity"] == pins, f"{label}: the identity must equal the pins of plain observe"
    e = with_execution["execution"]
    assert e["packed_bytes_limit"] == limit, e
    assert e["packed_bytes_needed"] > 67108864, e
    if e["backend"] == "cpu":
        packed = e["packed_bytes_needed"] <= limit
        assert e["cpu_packed"] is packed, e
        assert e["packed_bytes"] == (e["packed_bytes_needed"] if packed else 0), e
        if os_tag == "linux":
            assert e["fallback_reason"] is None, e
        else:
            # Step 2 has just admitted this Mac's Metal device, so a release binary that runs this
            # model on the CPU is a defect (a missing or wrong library, a model the bridge refuses).
            raise AssertionError(f"{label}: the Darwin release binary under auto ran on the CPU: "
                                 f"fallback_reason={e['fallback_reason']!r}")
    else:
        assert os_tag == "darwin" and e["backend"] == "metal", e
        assert "cpu_packed" not in e and e["packed_bytes"] == 0 and e["fallback_reason"] is None, e
        assert e["metal_device"] and e["startup_check"]["passed"] is True, e
    print(f"EXECUTION {label}: {json.dumps(e, sort_keys=False)}")
print("OBSERVE_EXECUTION_OK")
PYEOF
grep -q '^OBSERVE_EXECUTION_OK$' "$report/observe-execution-check.log"

# 6. Darwin: the keepsake Metal bridge through the release binary. The last line is one JSON
#    object: the device, its Apple GPU family and the bit-exact startup check.
if [[ $os_tag == darwin ]]; then
    "$z" self-check-metal 2> "$CARGO_TARGET_DIR/a18-self-check-metal.stderr" | redact_paths | tee "$report/self-check-metal.log"
    redact_paths < "$CARGO_TARGET_DIR/a18-self-check-metal.stderr" > "$report/self-check-metal.stderr.log"
    python3 -I - "$report/self-check-metal.log" <<'PYEOF' 2>&1 | redact_paths | tee "$report/self-check-metal-check.log"
import json, sys

lines = [line for line in open(sys.argv[1], "r", encoding="utf-8").read().splitlines() if line.strip()]
report = json.loads(lines[-1])
check = report["startup_check"]
assert report["metal_device"], report
assert check is not None and check["passed"] is True, report
assert check["max_abs_diff"] == 0 and check["bound"] == 0, check
assert check["comparisons"] > 0, check
if check["advisory_mismatches"]:
    print(f"NOTE advisory mismatches (a finding to report, not a refusal): {check['advisory_mismatches']} "
          f"of {check['advisory_comparisons']}; first: {check['advisory_first_mismatch']}")
print(f"KEEPSAKE_METAL device={report['metal_device']} family={report['metal_family']} "
      f"comparisons={check['comparisons']} advisory_mismatches={check['advisory_mismatches']}")
print("SELF_CHECK_METAL_OK")
PYEOF
    grep -q '^SELF_CHECK_METAL_OK$' "$report/self-check-metal-check.log"
fi

# 7. Record all 12 live AF_UNIX + SCM_RIGHTS Answer 13 wire exchanges and independently verify.
"$rec" "$z" "$report" 2>&1 | redact_paths | tee "$report/record-wire.log"
python3 -I verify_answer13_wire.py "$report" 2>&1 | redact_paths | tee "$report/verify_answer13_wire.log"

# 8. Write canonical RELEASE-RECORD-<os>.json beside build.txt and neon-decode.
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

# 9. Hand-in check: no record in the folder names a home directory.
check_record_folder "$report"
echo "ANSWER18_CHECK_PASS os=$os_tag z_bytes=$bytes"
