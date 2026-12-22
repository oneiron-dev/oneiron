#!/usr/bin/env bash
# head_move_marks.sh: A HEAD'S MOVE THAT WRITES ONLY THE CHANGED MARKS LEAVES THE MARKS A WHOLE WRITE LEAVES (row
# m3-head-move-marks-equal-a-whole-write; the owner's line 4, continuity: a head is where a seat reads from; q117 (b) and
# q124 (2) of row m3-talk-other-verbs-flat-in-old-vault). talk.head.move writes only the marks that differ. The keeper test
# keeper::a_head_move_writes_the_marks_from_the_turn_it_shares_with_the_head_down_and_the_line_is_the_whole_writes of
# packs/pack-talk/tests/talk/keeper.rs, by the Owner (shown every head), on its own throwaway vault in memory: no unit, no
# lane or trial folder, no key printed. The head goes across a fork, to a new turn under the first line, and back; after
# each move the talk.line rows are read from the Store and are the marks a whole write of that head leaves. (No test
# moves the head of a line that is owed, or one another machine's turns carried on.)
#   bash tools/m3/head_move_marks.sh
# One line: "head move marks: green: ..." or "head move marks: red: <why>". Builds with this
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
TEST=keeper::a_head_move_writes_the_marks_from_the_turn_it_shares_with_the_head_down_and_the_line_is_the_whole_writes
( cd "$ROOT" && PATH=$HOME/.cargo/bin:$PATH cargo test -q -p pack-talk --test talk "$TEST" -- --exact ) > "$T/run.log" 2>&1
rc=$?
passed=$(sed -n 's/^test result: ok\. \([0-9]*\) passed.*/\1/p' "$T/run.log" | head -1)
if [ "$rc" != 0 ] || [ "${passed:-0}" != 1 ]; then
  why=$(grep -m1 -A2 -E 'panicked|^error' "$T/run.log" | tr '\n' ' ' | cut -c1-500)
  echo "head move marks: red: ${why:-the test exited $rc with ${passed:-no} passed of 1}"
  exit 1
fi
echo "head move marks: green: after each move across a fork, forward and back, the marks equal a whole write of the same head"
