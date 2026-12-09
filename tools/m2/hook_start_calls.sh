#!/usr/bin/env bash
# hook_start_calls.sh: THE HOOK START'S COUNT OF DOOR CALLS, JUDGED ON EVERY HEAD (row
# hole-hook-start-check-runs-on-every-head; q194, q202: tools/m2/hook_start_time.sh, the check of hole 2 of ja-ocr's first
# real turn, ran on no head, and two landings took a start from 3 door calls to 5 and to 10 unseen).
#   [M1_PROGRAM=<oneiron>] bash tools/m2/hook_start_calls.sh
# Runs tools/m2/hook_start_time.sh as written (its own vault; with no M1_PROGRAM it builds this tree's program) and prints
# all it prints, its whole line "hook start: ..." with it. Judges ONLY the two counts of door calls in that line (on the
# empty vault and with the notes): the count is the same at any load, the times are not (the check's ratio and its 2 s
# are timing, read on a quiet host, and are not judged here). One last line: "hook start calls: green: <n> and <n>; the
# times are printed here and judged only on a quiet host" when the two counts are the same and at most 3, else
# "hook start calls: red: <the two counts>; ..." (or the check's line held no count). No retry, no wait.
# Exit 0 green, 1 red, 2 usage.
set -uo pipefail
[ $# -eq 0 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
exec < /dev/null
T=$(mktemp -d /tmp/m2-hook-calls.XXXXXX)
trap 'rm -rf "$T"' EXIT
bash "$HERE/hook_start_time.sh" | tee "$T/out"
rc=${PIPESTATUS[0]}
line=$(grep '^hook start: ' "$T/out" | tail -n 1)
re='door calls ([0-9]+) on the empty vault and ([0-9]+) with '
if [[ ! $line =~ $re ]]; then
  echo "hook start calls: red: no count of door calls in the line of tools/m2/hook_start_time.sh (exit $rc): ${line:-no line}"
  exit 1
fi
e=${BASH_REMATCH[1]} f=${BASH_REMATCH[2]}
if [ "$e" = "$f" ] && [ "$e" -le 3 ]; then
  echo "hook start calls: green: $e and $f; the times are printed here and judged only on a quiet host"
  exit 0
fi
echo "hook start calls: red: $e and $f; the door calls of the start on the empty vault and with the notes must be the same and at most 3"
exit 1
