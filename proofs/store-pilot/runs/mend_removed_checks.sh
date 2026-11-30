#!/bin/bash
# That the third pass's run can fail: the pilot (with the mended model) against a Store with one
# mend taken out at a time, then the file is put back and checked byte for byte.
#   rule-a-off:  a put under another kind writes no delete first (PF-1, form 1)
#   rule-b-off:  a change of the kinds known moves no reader (PF-1, form 2)
#   disarm-off:  a crash point stays armed after a call that did not reach it (the seam's trap)
CORE=/home/lexi/orchestrator-rack/work/core-trial-build/build/w3/store-3/core
SRC=$CORE/crates/store/src
KEEP=$CORE/proofs/store-pilot/runs/kept-sources
cd "$CORE" || exit 1
mkdir -p "$KEEP"
cp "$SRC/state.rs" "$SRC/engine.rs" "$KEEP/"
take_out() { # file, text, replacement
  python3 -I - "$1" "$2" "$3" <<'EOF'
import sys
path, old, new = sys.argv[1], sys.argv[2], sys.argv[3]
s = open(path).read()
assert s.count(old) == 1, f"{old!r} is not once in {path}"
open(path, "w").write(s.replace(old, new))
EOF
}
check() { # name, file
  local name=$1 file=$2
  echo "== $name: started $(date -Is)"
  local t0
  t0=$(date +%s.%N)
  PROPTEST_CASES=2000 nice -n 10 cargo test -p proof-store-pilot -- --nocapture the_store_holds 2>&1 \
    | grep -E "panicked at|Test failed|minimal failing|store pilot|test result" | cut -c1-1500 | tail -n 8
  echo "== $name: wall $(echo "$(date +%s.%N) - $t0" | bc) s"
  cp "$KEEP/$(basename "$file")" "$file"
  cmp "$KEEP/$(basename "$file")" "$file" && echo "== $name: $(basename "$file") put back"
}
take_out "$SRC/state.rs" "                    if let Some(old) = next.rows.get(key)
                        && old.kind != row.kind" "                    if let Some(old) = next.rows.get(key)
                        && old.kind != row.kind
                        && false"
check rule-a-off "$SRC/state.rs"
take_out "$SRC/state.rs" "if changes_what_is_shown && self.seq > 0 {" "if changes_what_is_shown && self.seq > 0 && false {"
check rule-b-off "$SRC/state.rs"
take_out "$SRC/engine.rs" "            *hold(&self.stop_after) = None;" "            let _ = &self.stop_after;"
check disarm-off "$SRC/engine.rs"
rm -r "$KEEP"
echo "== all put back; the Store's tests once more"
nice -n 10 cargo test -p core-store 2>&1 | grep -E "test result|FAILED|panicked"
echo "SOL-DONE-WATCH mend removed checks ended"
