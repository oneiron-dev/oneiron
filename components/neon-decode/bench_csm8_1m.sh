#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# The 1,000,000-turn benchmark of the exact index and its exact-memory mode: build the vault, check it, run the
# per-token latency measurement. Usage: bench_csm8_1m.sh VAULT_DIR TOKENIZER_JSON [RESULT_JSON] [build]
#   VAULT_DIR       the vault folder (about 11 GB for both codecs); built first when the 4th word is "build"
#                   (TURNS turns, default 1,000,000)
#   TOKENIZER_JSON  the Qwen3.5-0.8B tokenizer.json (248,070 ids); its file name and SHA-256 go in the result
#   RESULT_JSON     where the runs are appended; default BENCH-1M-RESULT.json in the target folder (the recorded
#                   file beside this script is part of the package's seal and is never written)
# CARGO names the cargo to call (default cargo); the binaries are found under ${CARGO_TARGET_DIR:-target}.
# TOKENS_DIR, when set, names a folder for one JSON line per measured token (about 500 bytes a token).
# The zstd-1 arm needs the feature index-zstd, which takes effect on Linux only (the system libzstd); on another
# system the files are mapped as plain read-only files (no sealed memfd) and major faults are not counted.
# Every run is one thread; the runs go one after another, never two at once. Each run copies the files of an
# arm into sealed memfds and maps those (as a decoding process receives them; --backing file maps the vault's files).
# STEPS names the steps to run (default: all of them, in this order):
#   lookup primary zstd sweep dense optz cache repeat tail tailindex
# The primary configuration runs at full size; the other steps run a REDUCED case set (about a seventh: every
# class, the one-token classes 300 cases or all there are, common the largest), so the matrix fits in an hour.
set -eu
vault=${1:?vault folder}
tokenizer=${2:?tokenizer.json}
here=$(cd "$(dirname "$0")" && pwd -P)
cargo=${CARGO:-cargo}
targets=${CARGO_TARGET_DIR:-$here/target}
result=${3:-$targets/BENCH-1M-RESULT.json}
cd "$here"

# SKIP_BUILD=1 runs the binaries already built.
if [ -z "${SKIP_BUILD:-}" ]; then
  $cargo build --locked --features index-zstd,lean --profile release-index --example bench_csm8_1m
  $cargo build --locked --features index-zstd,lean --release --example bench_csm8_1m
fi
fast=$targets/release-index/examples/bench_csm8_1m
shipped=$targets/release/examples/bench_csm8_1m

if [ "${4:-}" = build ]; then
  "$fast" build --out "$vault" --turns "${TURNS:-1000000}" --codec both
  "$fast" verify --dir "$vault"
fi
steps=" ${STEPS:-lookup primary zstd sweep dense optz cache repeat tail tailindex} "
want() { case "$steps" in *" $1 "*) return 0 ;; *) return 1 ;; esac; }
if want lookup; then
  "$fast" lookup --dir "$vault" --codec lz4
  "$fast" lookup --dir "$vault" --codec zstd
fi

# READER_VERSION names the state of the index reader in the result; LABEL_SUFFIX is added to every run's label
# (to tell runs of another reader state apart); ZSTD_CACHES overrides step 2's cache states.
# RUN_ARGS (words) go before every run's own options and win over them (the first of a repeated option counts):
# e.g. RUN_ARGS="--rare 6 --first 6 --common 4 --per-class 4 --miss 8" for a quick pass on a small vault.
read -r -a run_args <<< "${RUN_ARGS:-}"
common=(--dir "$vault" --tokenizer "$tokenizer" --out "$result" --append --reader-version "${READER_VERSION:-}" ${run_args[@]+"${run_args[@]}"})
rows() { if [ -n "${TOKENS_DIR:-}" ]; then printf '%s\n' --tokens-out "$TOKENS_DIR/$1.jsonl"; fi; }
# The reduced case set: rare 16 (8 newest in a part, 8 in the tail), one-token classes 300 (normal_first and
# common_first hold 160 and 128), common 40, overwrite / normal / fresh 10, miss 20.
reduced=(--rare 16 --first 300 --common 40 --per-class 10 --miss 20)
# 1. The primary configuration, LZ4, max_hits_examined 256: cold 16 MiB, cold 64 MiB, warm 64 MiB. Full size.
if want primary; then
  "$fast" run "${common[@]}" $(rows primary-lz4) --profile-label release-index --label primary${LABEL_SUFFIX:-} \
    --codecs lz4 --caches cold1024,cold4096,warm4096 --max-hits 256
fi
# 2. The primary configuration, zstd-1: cold 16 MiB and warm 64 MiB, half the cases.
if want zstd; then
  "$fast" run "${common[@]}" $(rows primary-zstd) --profile-label release-index --label primary-zstd-half${LABEL_SUFFIX:-} \
    --rare 200 --per-class 50 --miss 50 --codecs zstd --caches "${ZSTD_CACHES:-cold1024,warm4096}" --max-hits 256
fi
# 3. The price list of max_hits_examined, LZ4, cold 16 MiB, the reduced set (256 is the reduced set's baseline).
if want sweep; then
  "$fast" run "${common[@]}" $(rows sweep) --profile-label release-index --label sweep${LABEL_SUFFIX:-} "${reduced[@]}" \
    --codecs lz4 --caches cold1024 --max-hits 16,64,256,512,1024,2048,4096,16384
fi
# 4. Form B: the same parts as derived dense pairs (no unpack, no opened-page cache), the same tail, reduced set.
if want dense; then
  [ -f "$vault/dense/manifest.json" ] || "$fast" derive-dense --dir "$vault" --codec lz4
  "$fast" run "${common[@]}" $(rows dense) --profile-label release-index --label dense${LABEL_SUFFIX:-} "${reduced[@]}" \
    --codecs dense --caches cold1024 --max-hits 256
fi
# 5. The package's shipping profile (opt-level "z"): LZ4, cold 16 MiB, 256, the reduced set.
if want optz; then
  "$shipped" run "${common[@]}" $(rows opt-z) --profile-label release --label opt-z${LABEL_SUFFIX:-} "${reduced[@]}" \
    --codecs lz4 --caches cold1024 --max-hits 256
fi
# 6. The opened-page cache from 16 MiB to 1 GiB, warm, for the classes miss and normal (LZ4).
if want cache; then
  "$fast" run "${common[@]}" $(rows cache) --profile-label release-index --label cache${LABEL_SUFFIX:-} --per-class 20 --miss 40 \
    --codecs lz4 --classes miss,normal --caches warm1024,warm4096,warm16384,warm65536 --max-hits 256
fi
# 7. The reduced set's cold 16 MiB twice more (with the sweep's 256 point: three runs), for the spread.
if want repeat; then
  "$fast" run "${common[@]}" $(rows repeat) --profile-label release-index --label repeat${LABEL_SUFFIX:-} "${reduced[@]}" \
    --codecs lz4 --caches cold1024 --max-hits 256 --repeats 2
fi
# 8. The tail alone (no part), as the reader answers it by default (through its derived index), the reduced set.
if want tail; then
  "$fast" run "${common[@]}" $(rows tail) --profile-label release-index --label tail-alone${LABEL_SUFFIX:-} "${reduced[@]}" \
    --codecs tail --caches cold1024 --max-hits 256
fi
# 9. The tail scanned against the tail answered through its derived index: both modes in one process, each case
#    run in both (the order rotated by case), every token's answer compared between them; the primary
#    configuration (LZ4, cold 16 MiB, 256) and the tail alone, both at full size.
if want tailindex; then
  "$fast" run "${common[@]}" $(rows tail-index-primary) --profile-label release-index --label tail-index-primary${LABEL_SUFFIX:-} \
    --codecs lz4 --caches cold1024 --max-hits 256 --tail-index off,attach
  "$fast" run "${common[@]}" $(rows tail-index-tail-alone) --profile-label release-index \
    --label tail-index-tail-alone${LABEL_SUFFIX:-} --codecs tail --caches cold1024 --max-hits 256 --tail-index off,attach
fi
