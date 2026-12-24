#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Answer 28 offline check of the exact index and the exact memory, on Linux or macOS, with no GPU and no model file:
# - PACKAGE.sha256 (if present) and the external stanzas of Cargo.lock (0 new crates)
# - every test suite of the workspace, with the default features and with all features
# - the wire tests of the exact memory on each model path alone (keepsake, qwen35)
# - Linux: the index suites again with `index-zstd` alone (codec 2 through the system libzstd)
# - the benchmark program on a small vault (2,000 turns), as a smoke test of its build and run commands
# Records go to target/evidence-a28 (and to OUT_DIR when set). Last step: check_no_home_paths.py on the record folder.
set -euo pipefail
cd "$(dirname "$0")"
source ./record_paths.sh

export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}"
export CARGO_INCREMENTAL=0
export CARGO_NET_OFFLINE=true
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-4}"
export RUST_TEST_THREADS="${RUST_TEST_THREADS:-2}"
export LC_ALL=C

report="$CARGO_TARGET_DIR/evidence-a28"
mkdir -p "$report"
record_paths_init "$report"
collect() {
    local status=$?
    if ! check_record_folder --quiet "$report"; then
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

case $(uname -s) in
    Darwin) digest() { shasum -a 256 "$@"; }; os_tag=darwin ;;
    Linux) digest() { sha256sum "$@"; }; os_tag=linux ;;
    *) echo 'Expected Linux or Darwin' >&2; exit 1 ;;
esac

# 1. The seal and the lock: the same crates as Answer 18.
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
    digest Cargo.lock
    if [[ -f PACKAGE.sha256 ]]; then digest PACKAGE.sha256; fi
} | redact_paths | tee "$report/build.txt"

run() {
    local name=$1
    shift
    cargo test --frozen --offline "$@" 2>&1 | redact_paths | tee "$report/$name.log"
}

# 2. Every suite. On macOS `index-zstd` has no effect (codec 2 is Linux only), so --all-features links there too.
run workspace --workspace
if [[ $os_tag == linux ]]; then all=(--workspace); else all=(-p neon-decode); fi
run all-features "${all[@]}" --all-features

# 3. The exact memory over the socket on each model path alone, and the tokenizer-bound tests.
run exact-memory-keepsake -p neon-decode --features keepsake --test exact_memory_wire --test device_eval
run exact-memory-qwen35 -p neon-decode --features qwen35 --test exact_memory_wire --test qwen35_wire --test exact_memory_gguf
run exact-memory-lean -p neon-decode --features lean --test exact_memory_tokenizer

# 4. Linux: codec 2 alone.
if [[ $os_tag == linux ]]; then
    run index-zstd -p neon-decode --features index-zstd --lib --test index_layout_vectors --test index_lookup \
        --test index_writer --test index_wire --test exact_memory_real_index --test exact_memory_index_differential
fi

# 5. The benchmark program on a small vault: build, verify, run. The 1,000,000-turn run is bench_csm8_1m.sh.
bench_features=lean
if [[ $os_tag == linux ]]; then bench_features=lean,index-zstd; fi
cargo build --frozen --offline --profile release-index --features "$bench_features" --example bench_csm8_1m 2>&1 \
    | redact_paths | tee "$report/bench-build.log"
bench="$CARGO_TARGET_DIR/release-index/examples/bench_csm8_1m"
small="$CARGO_TARGET_DIR/a28-small-vault"
rm -rf "$small"
"$bench" build --out "$small" --turns 2000 --codec lz4 2>&1 | redact_paths | tee "$report/bench-small-build.log"
"$bench" verify --dir "$small" 2>&1 | redact_paths | tee "$report/bench-small-verify.log"
"$bench" lookup --dir "$small" 2>&1 | redact_paths | tail -n 3 | tee "$report/bench-small-lookup.log"

# 6. One line per suite, and the sums.
python3 -I - "$report" <<'PYEOF' | tee "$report/SUMMARY.txt"
import pathlib, re, sys
report = pathlib.Path(sys.argv[1])
total = [0, 0, 0]
for log in sorted(report.glob("*.log")):
    sums = [0, 0, 0]
    for line in log.read_text(encoding="utf-8", errors="replace").splitlines():
        m = re.match(r"test result: \w+\. (\d+) passed; (\d+) failed; (\d+) ignored", line)
        if m:
            for i in range(3):
                sums[i] += int(m.group(i + 1))
    if any(sums):
        print(f"{log.name}: {sums[0]} passed, {sums[1]} failed, {sums[2]} ignored")
        total = [a + b for a, b in zip(total, sums)]
print(f"all suites: {total[0]} passed, {total[1]} failed, {total[2]} ignored")
sys.exit(1 if total[1] else 0)
PYEOF
echo "answer28_index_check: ok"
