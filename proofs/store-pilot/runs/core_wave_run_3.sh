#!/bin/bash
# Gate G1's run of the pilot on both engines (third and later runs of brief 06): the whole pilot
# (all its tests) once per engine, the two engines side by side, each on one thread, a debug build.
# Exits non-zero when the build or either engine's run fails; each run's own status is printed.
# Usage: core_wave_run_3.sh [cases per engine] [folder for the stores, best on tmpfs]
set -o pipefail
cd "$(dirname "$0")/../../.." || exit 1
cases=${1:-16000}
stores=${2:-}
export CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-4}
out=${stores:-.}
mkdir -p "$out" || exit 1
cargo test -p proof-store-pilot --features lmdb --no-run 2>&1 | tail -2 || { echo "== the pilot does not build"; exit 1; }
run() {
  local engine=$1 dir=$stores
  if [ -n "$dir" ]; then dir="$dir/$engine"; mkdir -p "$dir" || return 1; fi
  echo "== $engine, $cases cases, at $(git rev-parse --short HEAD), started $(date -Is)"
  STORE_PILOT_ENGINE=$engine STORE_PILOT_TMPDIR="$dir" PROPTEST_CASES=$cases \
    cargo test -p proof-store-pilot --features lmdb -- --nocapture --test-threads=1 > "$out/$engine.raw" 2>&1
  local status=$?
  grep -E "^test |panicked|Test failed|minimal failing|store pilot|test result" "$out/$engine.raw" | cut -c1-4000
  echo "== $engine ended $(date -Is), cargo status $status"
  return $status
}
run journal > "$out/journal.out" 2>&1 &
journal=$!
run lmdb > "$out/lmdb.out" 2>&1 &
lmdb=$!
wait "$journal"; journal_status=$?
wait "$lmdb"; lmdb_status=$?
cat "$out/journal.out" "$out/lmdb.out"
echo "== statuses: journal $journal_status, lmdb $lmdb_status"
[ "$journal_status" -eq 0 ] && [ "$lmdb_status" -eq 0 ]
