#!/usr/bin/env bash
# turn_end_notes_since_start.sh: THE END HOOK ASKS ONLY FOR THE NOTES WRITTEN SINCE THE TURN'S START (row
# t29-turn-end-notes-since-start; TEAM-29 of the batch read of the TEAM: to name what a turn wrote, `hook end` asked
# notes.list at the place with no kind, no time and no count and dropped the older rows in its own process, so a turn
# that wrote nothing at a place of 32 notes pulled all 32 through the door to find none).
#   [M1_PROGRAM=<oneiron>] bash tools/m2/turn_end_notes_since_start.sh
# With no M1_PROGRAM, the program of this tree is built once (as tools/m2/start_opens_turn.sh builds it). The check is a
# scratch host of its own on this machine (tools/review/test_m2_builder.py's harness, a vault of its OWN); it touches no
# trial vault and no standing vault.
# 1. The booked check of the batch read, copied unchanged: tools/review/test_team_end_bytes.py (32 notes made before a
#    turn opens, none written in it; `hook end` goes through a meter at the door: the turn is kept Complete with no
#    `wrote:` line, and no notes.list reply the end received holds one of the 32).
# One line: "turn_end_notes_since_start: green (...)" or "turn_end_notes_since_start: red (<the first answer not
# expected>)"; lines "passed: ..." come before it. Exit 0 green, 1 red, 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
# shellcheck source=../m1/trees_program.sh
. "$HERE/../m1/trees_program.sh"
[ $# = 0 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
exec < /dev/null
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
T=$(mktemp -d /tmp/m2-turn-end-since.XXXXXX)
trap 'rm -rf "$T"' EXIT
WHY=""

build() {
  trees_program M1_PROGRAM oneiron
}

check() {
  build || return 1
  ( cd "$ROOT" && M1_PROGRAM=$M1_PROGRAM timeout 300 python3 -IB tools/review/test_team_end_bytes.py ) > "$T/booked.log" 2>&1 \
    || { WHY="the booked check of TEAM-29 (tools/review/test_team_end_bytes.py): $(grep -m1 -E 'AssertionError|Error|FAIL' "$T/booked.log" | cut -c1-300)"; return 1; }
  local measured
  measured=$(grep -m1 'old notes returned to end' "$T/booked.log" | cut -c1-200)
  echo "passed: the booked check of TEAM-29 (tools/review/test_team_end_bytes.py): $measured"
  WHY="the booked check of TEAM-29 passes as written: a turn that wrote nothing, at a place of 32 notes, is kept Complete with no 'wrote:' line, and the end's notes.list returned none of the 32 ($measured)"
}

if check; then echo "turn_end_notes_since_start: green ($WHY)"; exit 0
else echo "turn_end_notes_since_start: red (${WHY:-no answer})"; exit 1; fi
