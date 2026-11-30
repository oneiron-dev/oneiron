#!/bin/bash
# Gate G1's run of the pilot on both engines, the third run of brief 06: the whole pilot (all its
# tests) once per engine, the two engines side by side, each on one thread, a debug build.
# Usage: core_wave_run_3.sh [cases per engine] [folder for the stores, best on tmpfs]
cd "$(dirname "$0")/../../.." || exit 1
cases=${1:-16000}
stores=${2:-}
export CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-4}
cargo test -p proof-store-pilot --features lmdb --no-run 2>&1 | tail -2
run() {
  local engine=$1 dir=$stores
  if [ -n "$dir" ]; then dir="$dir/$engine"; mkdir -p "$dir"; fi
  echo "== $engine, $cases cases, at $(git rev-parse --short HEAD), started $(date -Is)"
  STORE_PILOT_ENGINE=$engine STORE_PILOT_TMPDIR="$dir" PROPTEST_CASES=$cases \
    cargo test -p proof-store-pilot --features lmdb -- --nocapture --test-threads=1 2>&1 \
    | grep -E "^test |panicked|Test failed|minimal failing|store pilot|test result" | cut -c1-4000
  echo "== $engine ended $(date -Is)"
}
run journal > "${stores:-.}/journal.out" 2>&1 &
run lmdb > "${stores:-.}/lmdb.out" 2>&1 &
wait
cat "${stores:-.}/journal.out" "${stores:-.}/lmdb.out"
