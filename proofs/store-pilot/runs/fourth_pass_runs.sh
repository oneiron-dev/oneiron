#!/bin/bash
# The runs of the fourth pass (the witness of a commit, a blob's use by row, the scrub): the short
# run (16 cases) and 2,000 cases on tmpfs for the journal engine; the short run through LMDB.
cd /home/lexi/orchestrator-rack/work/core-trial-build/build/w8/store-4/core || exit 1
run() {
  local name=$1 cases=$2 engine=$3 features=$4
  echo "== $name: $cases cases, engine $engine, stores in /tmp (tmpfs), started $(date -Is)"
  local t0
  t0=$(date +%s.%N)
  STORE_PILOT_ENGINE="$engine" PROPTEST_CASES=$cases \
    nice -n 10 cargo test -p proof-store-pilot $features -- --nocapture the_store_holds 2>&1 \
    | grep -E "panicked|Test failed|minimal failing|store pilot|test result" | cut -c1-6000
  echo "== $name: wall $(echo "$(date +%s.%N) - $t0" | bc) s, ended $(date -Is)"
}
unset STORE_PILOT_TMPDIR
run journal-tmpfs-16 16 journal ""
run journal-tmpfs-2000 2000 journal ""
run lmdb-tmpfs-16 16 lmdb "--features lmdb"
echo "== all done $(date -Is)"
