#!/bin/bash
# That the pilot can fail: the pilot (with the mended model) against a Store with one mend taken
# out at a time. Each case runs in a disposable copy of the committed tree, so the sources of the
# worktree are never changed; a replacement that matches no text stops the script.
#   rule-a-off:  a put under another kind or place writes no delete first (PF-1, form 1; card T8)
#   disarm-off:  a crash point stays armed after a call that did not reach it (the trap of StepFiles)
# Retired: rule-b-off (a change of the kinds known moved readers; card T8 made the table move no reader).
set -o pipefail
CORE=$(cd "$(dirname "$0")/../../.." && pwd)
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$CORE/target/mend-removed-checks}
export CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-4}
check() { # name, file under core/core-store/src, text, replacement
  local name=$1 file=$2 copy
  copy=$(mktemp -d) || exit 1
  git -C "$CORE" archive HEAD | tar -x -C "$copy" || { rm -rf "$copy"; exit 1; }
  python3 -I - "$copy/core/core-store/src/$file" "$3" "$4" <<'PY' || { echo "== $name: the text is not once in $file; stopped"; rm -rf "$copy"; exit 1; }
import sys
path, old, new = sys.argv[1], sys.argv[2], sys.argv[3]
s = open(path).read()
if s.count(old) != 1:
    sys.exit(1)
open(path, "w").write(s.replace(old, new))
PY
  echo "== $name: started $(date -Is)"
  (cd "$copy" && PROPTEST_CASES=2000 nice -n 10 cargo test -p proof-store-pilot -- --nocapture the_store_holds 2>&1) \
    | grep -E "panicked at|Test failed|minimal failing|store pilot|test result" | cut -c1-1500 | tail -n 8
  echo "== $name: pilot status ${PIPESTATUS[0]} (non-zero is the expected catch)"
  rm -rf "$copy"
}
check rule-a-off state.rs "&& (old.kind != row.kind || old.place != row.place)" "&& false && (old.kind != row.kind || old.place != row.place)"
check disarm-off step_files.rs "*hold(&self.armed) = None;" "let _ = &self.armed;"
echo "SOL-DONE-WATCH mend removed checks ended"
