#!/usr/bin/env bash
# team_at_once.sh: EIGHT BUILDERS AT ONCE IN ONE VAULT EACH CLAIM A ROW, READ BACK THEIR OWN TURN AND LAND THROUGH THE KEYED
# DOOR (row team-at-once: the proof the builders' move stands on). Its OWN vault on A and on B, scripted seats, no model
# call. It is tools/m2/team_seats.sh (eight builder keys attached as the lane attaches one, a place and a room each, seat-8
# two sessions under one key; at once each claims a different row of an imported table of ten, writes notes, sends one
# write twice, keeps a long turn and reads its own turn back whole from host B, hands in with a run receipt of its head
# and lands; no claim held twice, no note lost or doubled), with what waited on the signing rows added in the same vault
# (tools/m2/team_at_once_more.sh, its M2_TEAM_MORE): eight writes that each seat's own key must sign wait at once, each
# seat reads only its own frame (no seat reads another's pending signing request), all eight are signed at once and land
# as their seats; after the last landing the table reads ten rows, eight landed, each with its commit.
#   [M1_PROGRAM=<oneiron>] [M1_HOST_B=<ssh name>] bash tools/m2/team_at_once.sh [--keep]
# One line: "team_at_once: green (...)" or "team_at_once: red: <the first answer not expected>"; the "passed: ..." lines
# come before it, each printed as its stage passes. Exit 0 green, 1 red, 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
case "${1:-}" in ""|--keep) ;; *) sed -n '2,14p' "$0"; exit 2 ;; esac
OUT=$(mktemp /tmp/m2-team-at-once.XXXXXX)
trap 'rm -f "$OUT"' EXIT
# each stage's "passed: ..." line is printed as the stage passes (a cut run shows where it stood); the last line at the end
M2_TEAM_MORE="$HERE/team_at_once_more.sh" bash "$HERE/team_seats.sh" "$@" < /dev/null > "$OUT" 2>&1 &
pid=$!
tail -n +1 -s 1 --pid="$pid" -f "$OUT" 2> /dev/null | grep --line-buffered '^passed: '
wait "$pid"; code=$?
last=$(grep -E '^team_seats: (green|red)' "$OUT" | tail -1)
more=$(sed -n 's/^team_at_once_more: //p' "$OUT" | tail -1)
if [ "$code" = 0 ] && [[ "$last" == "team_seats: green ("* ]] && [ -n "$more" ]; then
  inner=${last#team_seats: green (}
  echo "team_at_once: green (${inner%)}; $more)"
  exit 0
fi
[ -n "$last" ] || last="team_seats: red: no line (exit $code): $(tail -n 3 "$OUT" | tr '\n' ' ' | cut -c1-300)"
echo "team_at_once: red: ${last#team_seats: red: }"
exit 1
