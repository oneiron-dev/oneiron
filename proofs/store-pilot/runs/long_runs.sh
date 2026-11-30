#!/bin/bash
# The long runs of the pilot: 2,000 cases on tmpfs, 2,000 on the ext4 disk, 20,000 on tmpfs.
cd /home/lexi/orchestrator-rack/work/core-trial-build/build/w2/store-pilot/core || exit 1
run() {
  local name=$1 cases=$2 dir=$3
  echo "== $name: $cases cases, stores in ${dir:-/tmp}, started $(date -Is)"
  local t0=$(date +%s.%N)
  if [ -n "$dir" ]; then mkdir -p "$dir"; fi
  STORE_PILOT_TMPDIR="$dir" PROPTEST_CASES=$cases nice -n 10 cargo test -p proof-store-pilot -- --nocapture the_store_holds 2>&1 \
    | grep -E "panicked|Test failed|minimal failing|store pilot|test result" | cut -c1-4000
  echo "== $name: wall $(echo "$(date +%s.%N) - $t0" | bc) s, ended $(date -Is)"
  if [ -n "$dir" ]; then rmdir "$dir" 2>/dev/null; fi
}
unset STORE_PILOT_TMPDIR
run tmpfs-2000 2000 ""
run ext4-2000 2000 /home/lexi/orchestrator-rack/work/core-trial-build/build/w2/store-pilot/core/proofs/store-pilot/runs/scratch
run tmpfs-20000 20000 ""
echo "== all done $(date -Is)"
