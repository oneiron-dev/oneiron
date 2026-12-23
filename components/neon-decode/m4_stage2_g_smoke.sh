#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Sealed M4 queue: real Recipe G, no fallback, no network, no draft.
# On exit: check_no_home_paths.py on the record folder, then the copy to OUT_DIR.
set -euo pipefail
unset CDPATH
cd "$(dirname "$0")"
source ./record_paths.sh
[[ $(uname -s) == Darwin && $(uname -m) == arm64 ]]
: "${TMPDIR:?need private temp directory}" "${NEON_QWEN35_GGUF:?need pinned GGUF}"
[[ -r $NEON_QWEN35_GGUF ]]
mkdir -p target/evidence
report=target/evidence
record_paths_init "$report"
rm -f "$report"/{smoke.json,s3.json,pins.json,s4.jsonl,timed.jsonl}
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
bash stage2_check.sh 2>&1 | redact_paths | tee "$report/check.log"
export NEON_QWEN35_METALLIB="$PWD/target/release/qwen35_metal.metallib"
target/release/examples/s7_g 2>&1 | redact_paths | tee "$report/smoke.log"
