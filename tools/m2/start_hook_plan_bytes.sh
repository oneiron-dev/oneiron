#!/usr/bin/env bash
# start_hook_plan_bytes.sh: THE START HOOK READS ONLY THE PART OF THE PLAN IT SHOWS
# (row t24-start-hook-plan-bytes; the batch read of the TEAM, finding TEAM-24).
#   [M1_PROGRAM=<oneiron>] bash tools/m2/start_hook_plan_bytes.sh
# The finding's booked check, as written: tools/review/test_team_plan_bytes.py, in a throwaway vault of its own (the
# real program; a meter between the hook and the door counts each answer's bytes and whether the plan's unshown tail
# is in it). Plans of 2,048 and 49,152 characters with the same tail marker: the hook shows the same first 1,200
# characters of each and no answer of the door carries the tail. With no M1_PROGRAM the program of this tree is
# built. No ssh, no push, no unit.
# One line: "start_hook_plan_bytes: green (...)" or "start_hook_plan_bytes: red: <...>". Exit 0 green, 1 red,
# 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
# shellcheck source=../m1/trees_program.sh
. "$HERE/../m1/trees_program.sh"
[ $# -eq 0 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
exec < /dev/null
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
T=$(mktemp -d /tmp/m2-plan-bytes.XXXXXX)
trap 'rm -rf "$T"' EXIT
WHY=""; SAID=""

build() {
  trees_program M1_PROGRAM oneiron
}

check() {
  build || return 1
  ( cd "$ROOT" && M1_PROGRAM=$M1_PROGRAM python3 -IB tools/review/test_team_plan_bytes.py ) > "$T/booked" 2>&1 \
    || { WHY="the booked check of TEAM-24 fails: $(grep -m1 -E '^(AssertionError|[A-Za-z]*Error)|^plan lengths' "$T/booked" | cut -c1-300)"; return 1; }
  local line; line=$(grep -m1 '^plan lengths ' "$T/booked")
  [ -n "$line" ] || { WHY="the booked check printed no line of the plans: $(tail -c 300 "$T/booked" | tr '\n' ' ')"; return 1; }
  SAID="the booked check of TEAM-24 as written: $line"
}

if check; then echo "start_hook_plan_bytes: green ($SAID)"; exit 0; fi
echo "start_hook_plan_bytes: red: ${WHY:-no answer}"; exit 1
