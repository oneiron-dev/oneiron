#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# M4 sealed queue entry. Toolchain, TMPDIR and six pinned chat assets come
# from the door. The only live Metal calls are the bridge tests/self-check.
# Last step before the copy to OUT_DIR: check_no_home_paths.py on the record folder.
set -euo pipefail
unset CDPATH
cd "$(dirname "$0")"
source ./record_paths.sh
[[ $(uname -s) == Darwin && $(uname -m) == arm64 ]]
: "${TMPDIR:?need sealed TMPDIR}" "${NEON_QWEN3_TOKENIZER:?need pinned chat assets}"
mkdir -p target/evidence
record_paths_init target/evidence
bash measure.sh 2>&1 | redact_paths | tee target/evidence/measure.log
check_record_folder target/evidence
if [[ -n ${OUT_DIR:-} ]]; then
    mkdir -p "$OUT_DIR"
    if [[ ! $OUT_DIR -ef target/evidence ]]; then cp -R target/evidence/. "$OUT_DIR/"; fi
fi
