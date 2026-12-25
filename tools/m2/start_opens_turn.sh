#!/usr/bin/env bash
# start_opens_turn.sh: A VALID SessionStart WITHOUT PROMPT TEXT OPENS ITS TURN (row t07-start-opens-turn; TEAM-07 of the
# batch read of the TEAM: `hook start` read no room when its input held no words, so a harness's SessionStart, which
# names its session and no prompt, opened no turn, and a session that died before its end left the Owner no start).
#   [M1_PROGRAM=<oneiron>] bash tools/m2/start_opens_turn.sh
# With no M1_PROGRAM, the program of this tree is built once (as tools/m2/write_retry_once.sh builds it). Each part is a
# scratch host of its own on this machine (tools/review/test_m2_builder.py's harness); it touches no trial vault and no
# standing vault.
# 1. The booked check of the batch read, copied unchanged: tools/review/test_team_kit_day.py
#    Team.test_a_session_start_without_prompt_opens_a_turn (a SessionStart JSON with a session and no prompt, given a
#    place and a room: exit 0, nothing on the standard error, the room holds one turn and it is Incomplete).
# 2. tools/m2/start_opens_turn_client.py: that open turn begins as a start opens it and names its session; the Stop of
#    the same session keeps the turn as that same turn, Complete, with what was said, and the room holds one turn.
# One line: "start_opens_turn: green (...)" or "start_opens_turn: red (<the first answer not expected>)"; lines
# "passed: ..." come before it. Exit 0 green, 1 red, 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
# shellcheck source=../m1/trees_program.sh
. "$HERE/../m1/trees_program.sh"
[ $# = 0 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
exec < /dev/null
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
T=$(mktemp -d /tmp/m2-start-opens-turn.XXXXXX)
trap 'rm -rf "$T"' EXIT
WHY=""

build() {
  trees_program M1_PROGRAM oneiron
}

# run <name> <python file> <test>: one unittest against the program
run() {
  ( cd "$ROOT" && M1_PROGRAM=$M1_PROGRAM timeout 300 python3 -IB "$2" "$3" ) > "$T/$1.log" 2>&1 \
    || { WHY="$3 ($2): $(grep -m1 -E 'AssertionError|Error|FAIL' "$T/$1.log" | cut -c1-300)"; return 1; }
  echo "passed: $3 ($2): $(tail -1 "$T/$1.log")"
}

check() {
  build || return 1
  run booked tools/review/test_team_kit_day.py Team.test_a_session_start_without_prompt_opens_a_turn || return 1
  run session tools/m2/start_opens_turn_client.py StartOpensTurn.test_the_end_of_the_session_completes_the_turn_its_start_opened || return 1
  WHY="the booked check of TEAM-07 passes as written: a SessionStart with a session and no prompt opens one Incomplete turn in the room, nothing on the standard error; that turn names its session, and the Stop of the same session completes that same turn with what was said"
}

if check; then echo "start_opens_turn: green ($WHY)"; exit 0
else echo "start_opens_turn: red (${WHY:-no answer})"; exit 1; fi
