#!/bin/bash
# Objective 52, row 2: the runs of the pilot's large-file mix (and main mix) against a Store commit.
#   bash the_large_copies_runs.sh <commit of the Store> <cases> <first seed> <name> [shards]
# Runs HEAD's proofs/store-pilot against <commit>'s Store in a copy in TMPDIR. When <commit>'s
# core-store predates `large_list_in_memory` (e.g. 8f43f7f8a091 for P1), builds the pilot with
# `--no-default-features` so P1 tests the unmodified Store of <commit>; at HEAD (P2), builds with
# default features (`one-list` on). `TEST=<test>` selects the test (default:
# `tests::the_large_file_mix_holds_the_model`). `WHOLE=<folder>` keeps each shard's full output.
set -o pipefail
CORE=$(cd "$(dirname "$0")/../../.." && pwd)
commit=$1 cases=$2 seed=$3 name=$4 shards=${5:-1} test=${TEST:-tests::the_large_file_mix_holds_the_model}
if [ -z "$name" ]; then echo "usage: $0 <commit> <cases> <first seed> <name> [shards]"; exit 2; fi
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$CORE/target}/the-large-copies-runs
store=$(git -C "$CORE" rev-parse --short=12 "$commit") || exit 1
pilot=$(git -C "$CORE" rev-parse --short=12 HEAD) || exit 1
copy=${TMPDIR:-/tmp}/the-large-copies-runs-$store
rm -rf "$copy" && mkdir -p "$copy" || exit 1
trap 'rm -rf "$copy"' EXIT
git -C "$CORE" archive "$commit" | tar -x -C "$copy" || exit 1
rm -rf "$copy/proofs/store-pilot"
git -C "$CORE" archive HEAD proofs/store-pilot | tar -x -C "$copy" || exit 1
extra_cargo=()
if ! grep -q "fn large_list_in_memory" "$copy/core/core-store/src/door.rs"; then
  extra_cargo+=(--no-default-features)
fi
python3 -I - "$copy/proofs/store-pilot/src/runs.rs" "$cases" <<'PY' || { echo "== $name: count constants not found once in runs.rs; stopped"; exit 1; }
import sys
path, cases = sys.argv[1], int(sys.argv[2])
s = open(path).read()
for old, new in [
    ("pub(crate) const CASES_BEFORE_MERGE: u32 = 16;", f"pub(crate) const CASES_BEFORE_MERGE: u32 = {cases};"),
    ("pub(crate) const LARGE_FILE_CASES_BEFORE_MERGE: u32 = 32;", f"pub(crate) const LARGE_FILE_CASES_BEFORE_MERGE: u32 = {cases};"),
]:
    if s.count(old) != 1:
        sys.exit(1)
    s = s.replace(old, new)
open(path, "w").write(s)
PY
echo "== $name: $test, the Store of $store, the pilot of $pilot, $cases cases x $shards shards from" \
  "seed $seed, cargo flags (${extra_cargo[*]:-default}), stores in ${STORE_PILOT_TMPDIR:-${TMPDIR:-/tmp}}, started $(date -Is)"
t0=$(date +%s.%N)
bin=$(cd "$copy" && nice -n 10 cargo test --locked --offline -p proof-store-pilot "${extra_cargo[@]}" --no-run \
  --message-format=json 2> "$copy/build.err" | python3 -I -c '
import json, sys
for line in sys.stdin:
    m = json.loads(line) if line.startswith("{") else {}
    if m.get("reason") == "compiler-artifact" and m.get("executable") and m["target"]["name"] == "proof_store_pilot":
        print(m["executable"])')
if [ -z "$bin" ]; then echo "== $name: the pilot did not build"; tail -n 30 "$copy/build.err"; exit 1; fi
t1=$(date +%s.%N)
pids=()
for i in $(seq 0 $((shards - 1))); do
  (cd "$copy/proofs/store-pilot" && PROPTEST_RNG_SEED=$((seed + i)) nice -n 10 "$bin" --nocapture --exact "$test" \
    > "$copy/shard-$i.out" 2>&1) &
  pids+=($!)
done
status=0
for pid in "${pids[@]}"; do wait "$pid" || status=1; done
t2=$(date +%s.%N)
between() { python3 -I -c 'import sys; print(f"{float(sys.argv[2]) - float(sys.argv[1]):.1f}")' "$1" "$2"; }
for i in $(seq 0 $((shards - 1))); do
  out=$copy/shard-$i.out
  echo "-- shard $i, seed $((seed + i)):"
  grep -E "^(store pilot|moves stopped by hand|erase stopped by hand)|^test result" "$out" | cut -c1-8000
  panics=$(grep -c "panicked at" "$out")
  if [ "$panics" -gt 0 ]; then
    echo "-- shard $i: $panics panics (the first case that failed, then each shrink that still failed); the last:"
    grep -A1 "panicked at" "$out" | tail -n 2 | cut -c1-8000
  fi
  if [ -n "$WHOLE" ]; then cp "$out" "$WHOLE/$name-shard-$i.out"; fi
done
echo "== $name: status $status (0: no difference in any shard), the build $(between "$t0" "$t1") s," \
  "the runs $(between "$t1" "$t2") s, ended $(date -Is)"
exit "$status"
