#!/bin/bash
# Objective 52, row 1: the long runs of the pilot with the move of a large file among its calls.
#   bash the_move_runs.sh <commit of the Store> <cases> <first seed> <name> [shards]
# The pilot as committed at HEAD (proofs/store-pilot) runs its main run (`tests::the_store_holds`)
# against the Store of <commit>, in a copy of the committed tree: the tree of <commit> with HEAD's
# proofs/store-pilot, and the main run's count of cases (`CASES_BEFORE_MERGE`) set to <cases> in
# the copy alone, as the runs under runs/ always were. It is built once and runs as <shards>
# processes side by side (1 when not given), shard i from the seed <first seed> + i
# (`PROPTEST_RNG_SEED`): <cases> x <shards> cases in all. `TEST=<test>` runs that one test instead.
# The sources of the worktree are never changed; a replacement that matches no text stops the
# script; `WHOLE=<folder>` keeps each shard's whole output. P1 ran it at 8f43f7f8a091 (the head
# before the mend of finding 1), P2 at the head the row lands on; `the_move_runs.log` beside it
# has each run.
set -o pipefail
CORE=$(cd "$(dirname "$0")/../../.." && pwd)
commit=$1 cases=$2 seed=$3 name=$4 shards=${5:-1} test=${TEST:-tests::the_store_holds}
if [ -z "$name" ]; then echo "usage: $0 <commit> <cases> <first seed> <name> [shards]"; exit 2; fi
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$CORE/target}/the-move-runs
store=$(git -C "$CORE" rev-parse --short=12 "$commit") || exit 1
pilot=$(git -C "$CORE" rev-parse --short=12 HEAD) || exit 1
# One copy per Store, at the same place each time, so that a second run builds only what changed.
copy=${TMPDIR:-/tmp}/the-move-runs-$store
rm -rf "$copy" && mkdir -p "$copy" || exit 1
trap 'rm -rf "$copy"' EXIT
git -C "$CORE" archive "$commit" | tar -x -C "$copy" || exit 1
rm -rf "$copy/proofs/store-pilot"
git -C "$CORE" archive HEAD proofs/store-pilot | tar -x -C "$copy" || exit 1
python3 -I - "$copy/proofs/store-pilot/src/runs.rs" "$cases" <<'PY' || { echo "== $name: the count of cases is not once in runs.rs; stopped"; exit 1; }
import sys
path, cases = sys.argv[1], int(sys.argv[2])
old = "pub(crate) const CASES_BEFORE_MERGE: u32 = 16;"
s = open(path).read()
if s.count(old) != 1:
    sys.exit(1)
open(path, "w").write(s.replace(old, f"pub(crate) const CASES_BEFORE_MERGE: u32 = {cases};"))
PY
echo "== $name: $test, the Store of $store, the pilot of $pilot, $cases cases x $shards shards from" \
  "seed $seed, stores in ${STORE_PILOT_TMPDIR:-${TMPDIR:-/tmp}}, started $(date -Is)"
t0=$(date +%s.%N)
bin=$(cd "$copy" && nice -n 10 cargo test --locked --offline -p proof-store-pilot --no-run \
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
  grep -E "^(store pilot|moves stopped by hand)|^test result" "$out" | cut -c1-8000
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
