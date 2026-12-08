#!/usr/bin/env bash
# head_move_marks.sh: A HEAD'S MOVE THAT WRITES ONLY THE CHANGED MARKS LEAVES THE MARKS A WHOLE WRITE LEAVES (row
# m3-head-move-marks-equal-a-whole-write; the owner's line 4, continuity: a head is where a seat reads from; q117 (b) and
# q124 (2) of row m3-talk-other-verbs-flat-in-old-vault). talk.head.move writes only the marks that differ, and the line
# whole where its from is none, the line is owed or another machine's turns carried the head. The keeper tests
# keeper::head_move_marks_* of packs/pack-talk/tests/talk/keeper.rs, by the Owner (shown every head), each on its own
# throwaway vault in memory: no unit, no lane or trial folder, no key printed. The oracle is today's whole write: the
# marks before a move with the main line to its head put, read up from the head by the stored turn rows.
#   runs     moves forward and back in a room with a thread, a member who joined late and a parent held from them:
#            after EVERY move the talk.line rows are the whole write's, and at each run's end the product's own whole
#            write of the same head (a move from none) changes no mark;
#   owed     the late member's move leaves the mark under the held parent unwritten and the line says owed; the
#            Owner's next move writes the line whole (that mark, above the turn the move's two ends share, is put
#            right) and the line says whole again;
#   carried  a second machine's turns carry the first machine's head on; its next move writes the line whole (the
#            mark under the carried turns is put) and the marks are the whole write's after each move.
#   bash tools/m3/head_move_marks.sh
# One line a move, then the last line: "head move marks: green: ..." or "head move marks: red: <why>". Builds with this
# tree's cargo.
# M3 piece: 5
# Exit 0 green, 1 red, 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
[ $# -eq 0 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
exec < /dev/null
T=$(mktemp -d /tmp/head-move-marks.XXXXXX)
trap 'rm -rf "$T"' EXIT
export CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-3}
( cd "$ROOT" && PATH=$HOME/.cargo/bin:$PATH cargo test -q -p pack-talk --test talk keeper::head_move_marks_ -- --nocapture --test-threads 1 ) > "$T/run.log" 2>&1
rc=$?
grep -E '^(runs|owed|carried)[:,]' "$T/run.log"
moves=$(grep -cE '^(runs|owed|carried), .* marks put; ' "$T/run.log")
passed=$(sed -n 's/^test result: ok\. \([0-9]*\) passed.*/\1/p' "$T/run.log" | head -1)
if [ "$rc" != 0 ] || [ "${passed:-0}" != 3 ]; then
  why=$(grep -m1 -A2 -E 'panicked|^error' "$T/run.log" | tr '\n' ' ' | cut -c1-500)
  echo "head move marks: red: ${why:-the tests exited $rc with ${passed:-no} passed of 3}"
  exit 1
fi
grep -q '^owed: the next move wrote the line whole' "$T/run.log" || { echo "head move marks: red: the owed case printed no whole write"; exit 1; }
grep -q '^carried: the move from the carried head wrote the line whole' "$T/run.log" || { echo "head move marks: red: the carried case printed no whole write"; exit 1; }
echo "head move marks: green: after each of $moves moves in the three cases (runs forward and back, the line owed, the head carried by another machine's turns) the marks equal a whole write of the same head"
