#!/usr/bin/env bash
# team4_recall_cut_cross.sh: TEAM3-09 crossed, on a scratch host of this check's own (tools/m1/lib.sh).
# Two phases in one room of 64 Complete turns of 70,000 bytes: (1) a query that matches no note and no turn
# must render no prior turn, move no tail marker, and move less than one raw copy of all 64 turns; (2) a word at about byte 2000 of the newest turn's last message, inside SCORE_BYTES=4096, must
# read that turn whole and recall it by id. The original sessions_recall_no_match.py asserts only the
# absence of a tail marker; it does not measure the bound and does not require a match to still recall.
# One line a phase, then the last line green/red. No model, no B, no lane or trial vault, no key printed.
#   [M1_PROGRAM=<oneiron>] bash tools/m2/team4_recall_cut_cross.sh [--keep]
# Exit 0 green, 1 red, 2 usage/fixture.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=turn_sessions.sh
eval "$(sed '/^turn_sessions() {/,$d' "$HERE/turn_sessions.sh")"
while [ $# -gt 0 ]; do
  case "$1" in
    --keep) M1_KEEP=1; shift ;;
    *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;;
  esac
done
exec < /dev/null
need_a && need_pack notes && need_pack talk && make_person > /dev/null || { echo 'fixture setup failed'; exit 2; }
python3 -IBu "$HERE/team4_recall_cut_cross.py" "$M1_PROGRAM" "$T" "$KA" "$PLACE" "$ROOM"
