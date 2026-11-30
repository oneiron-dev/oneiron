#!/bin/bash
# After the mend of PF-2 (the LMDB engine closes its environment with its store): the LMDB runs again.
cd /home/lexi/orchestrator-rack/work/core-trial-build/build/w3/store-3/core || exit 1
run() {
  local name=$1 cases=$2 dir=$3
  echo "== $name: $cases cases, engine lmdb, stores in ${dir:-/tmp}, started $(date -Is)"
  local t0
  t0=$(date +%s.%N)
  if [ -n "$dir" ]; then mkdir -p "$dir"; fi
  STORE_PILOT_ENGINE=lmdb STORE_PILOT_TMPDIR="$dir" PROPTEST_CASES=$cases \
    nice -n 10 cargo test -p proof-store-pilot --features lmdb -- --nocapture the_store_holds 2>&1 \
    | grep -E "panicked|Test failed|minimal failing|store pilot|test result" | cut -c1-6000
  echo "== $name: wall $(echo "$(date +%s.%N) - $t0" | bc) s, ended $(date -Is)"
  if [ -n "$dir" ]; then rmdir "$dir" 2>/dev/null; fi
}
unset STORE_PILOT_TMPDIR
echo "== after the mend of PF-2 (lmdb.rs: OwnedEnv), $(date -Is)"
run lmdb-tmpfs-2000-after-pf-2 2000 ""
run lmdb-ext4-2000-after-pf-2 2000 /home/lexi/orchestrator-rack/work/core-trial-build/build/w3/store-3/core/proofs/store-pilot/runs/scratch
echo "SOL-DONE-WATCH lmdb runs after PF-2 ended"
