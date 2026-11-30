#!/bin/bash
# The runs of the third pass against the mended Store (store-20): 2,000 cases on tmpfs, 2,000 on
# the ext4 disk, 20,000 on tmpfs (the journal engine); then the same calls through the LMDB engine
# (feature `lmdb`): 200 and 2,000 cases on tmpfs and 200 on ext4. Each case is 1 to 60 calls.
cd /home/lexi/orchestrator-rack/work/core-trial-build/build/w3/store-3/core || exit 1
SCRATCH=/home/lexi/orchestrator-rack/work/core-trial-build/build/w3/store-3/core/proofs/store-pilot/runs/scratch
run() {
  local name=$1 cases=$2 dir=$3 engine=$4 features=$5
  echo "== $name: $cases cases, engine $engine, stores in ${dir:-/tmp}, started $(date -Is)"
  local t0
  t0=$(date +%s.%N)
  if [ -n "$dir" ]; then mkdir -p "$dir"; fi
  STORE_PILOT_ENGINE="$engine" STORE_PILOT_TMPDIR="$dir" PROPTEST_CASES=$cases \
    nice -n 10 cargo test -p proof-store-pilot $features -- --nocapture the_store_holds 2>&1 \
    | grep -E "panicked|Test failed|minimal failing|store pilot|test result" | cut -c1-6000
  echo "== $name: wall $(echo "$(date +%s.%N) - $t0" | bc) s, ended $(date -Is)"
  if [ -n "$dir" ]; then rmdir "$dir" 2>/dev/null; fi
}
unset STORE_PILOT_TMPDIR
run journal-tmpfs-2000 2000 "" journal ""
run journal-ext4-2000 2000 "$SCRATCH" journal ""
run journal-tmpfs-20000 20000 "" journal ""
run lmdb-tmpfs-200 200 "" lmdb "--features lmdb"
run lmdb-tmpfs-2000 2000 "" lmdb "--features lmdb"
run lmdb-ext4-200 200 "$SCRATCH" lmdb "--features lmdb"
echo "== all done $(date -Is)"
echo "SOL-DONE-WATCH store-pilot third pass runs ended"
