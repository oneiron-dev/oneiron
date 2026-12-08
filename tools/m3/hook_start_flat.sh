#!/usr/bin/env bash
# hook_start_flat.sh: A SESSION'S FIRST HOOK START AND A PAGE OF THE ROOM TAKE THE SAME TIME IN A YEAR-OLD VAULT (row
# m3-hook-start-flat-in-year-old-vault; the owner's line 1, usable: every session of every lead begins with this start;
# q148 (2) and (4) measured the first start 0.123 to 0.609 s and a page of the room 0.029 to 0.094 s from 0 to 20000 acts).
# Its OWN throwaway vault on A (this machine) and B (a second host on this machine; no ssh; one company, so one replica's
# work counts), made and removed: no unit, no lane or trial folder, no lead started, no model, no key printed.
#   move    one fixture company (p1) moves in by the one command (tools/m3/move_company_in.sh), its kit in its folder;
#   fill    two stages: SMALL, the room holds 400 turns and the company's place 64 notes of each kind the start lists
#           (plan, decision, result, memory; 4 of them tagged charter), and LARGE, 3000 turns and 3000 notes (the size
#           of the largest room there); THE FASTEST FILL of the other flat checks: the Owner's posts on the room's trunk
#           through A's door, one request a turn on the head the one before gave, and the notes in batches of 50;
#   rest    after each fill the vault comes to rest before any clock (q115): A's commit number held still 5 s;
#   clock   at each stage, through the lead's kit as a lead makes them: a session's FIRST hook start (q114: every timed
#           start names a session of its own) and a page of the room (talk_read_room, 64 whole turns); then EACH PART
#           of the start (notes.find of the task's words, notes.list of plan, decision, result, charter, memory 64,
#           talk.read.room headers 64, oldest 256 cut 400, newest 64 cut 4096, checkin.open_asks) through the kit's MCP
#           server; five runs a call after one warm-up (printed, not counted), every time printed, the median counted.
#           ONE SIZE AT BOTH STAGES: each answer's count is printed and a stage whose counts differ from the small
#           stage's is red by name ("answers of different sizes"). The find of a word that stands in EVERY note is the
#           row m3-find-common-word-flat-after-a-write's: its median and share are printed, not bounded.
# GREEN: at the large stage the first start's median and the page's median are each within 1.5 times their median at
# the small stage. Else one line a cost that grows: "GROWS: <call>: <small> s at <n> turns, <large> s at <m> turns".
# Every part's growth is printed beside it ("part grows" when over 1.5), for the row's mend.
# With no M1_PROGRAM it builds this tree's program first (cargo).
#   [M1_PROGRAM=<oneiron>] [M3_STAGES=400,3000] [M3_NOTES=64,3000] bash tools/m3/hook_start_flat.sh [--keep]
# One line a stage's fill, one a call at each stage, then the last line: "hook start flat: green: a first start and a
# page of the room take the same time in a year-old vault ..." or "hook start flat: red, <why>"; exit 0, 1, 2 (usage).
# M3 piece: 5
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd); m2=$(cd "$here/../m2" && pwd)
KEEP=""
while [ $# -gt 0 ]; do
  case "$1" in
    --keep) KEEP=--keep; shift ;;
    *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;;
  esac
done
set -- $KEEP
eval "$(sed -e '/^team_claim_dep() {/,$d' -e "s|^HERE=.*|HERE=$m2|" "$m2/team_claim_dep.sh")"
# shellcheck source=move_company_in.sh
. "$here/move_company_in.sh"
red() { echo "hook start flat: red, $1"; exit 1; }
build || red "$WHY"
need_a && need_pack notes && need_pack talk && need_b || red "$WHY"
PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
export M3_T=$T M3_PA=$PA M3_DOOR_A=$DOOR_A M3_M2=$m2 M3_HERE=$here M3_STAGES=${M3_STAGES:-400,3000} M3_NOTES=${M3_NOTES:-64,3000}
c=p1; w=alder; F=$T/folder-$c
mkdir -p "$F" || red "no folder for $c"
printf '# Handover of %s\nNEXT: fold the %s ledger and measure the margin notes.\n' "$c" "$w" > "$F/HANDOVER.md"
t0=$(date +%s.%N)
move_company_in "$c" "$F" > "$T/move.$c" 2>&1 || red "$c did not move in: $WHY $(first "$T/move.$c")"
secs=$(python3 -I -c "import sys; print('%.2f' % (float(sys.argv[2]) - float(sys.argv[1])))" "$t0" "$(date +%s.%N)")
python3 -I -c 'import json, sys; print(json.dumps(dict(zip(["name", "word", "person", "place", "room", "handover", "folder"], sys.argv[1:]))))' \
  "$c" "$w" "$LEAD" "$COMPANY" "$ROOM" "$HANDOVER" "$F" > "$T/company.json"
echo "move $c: green in ${secs} s (room ${ROOM:0:12}, lead ${LEAD:0:12})"
python3 -I "$here/hook_start_flat.py" 2> "$T/clock.err"; rc=$?
if [ "$rc" != 0 ] && [ -s "$T/clock.err" ]; then echo "(its standard error: $(tail -n 3 "$T/clock.err" | tr '\n' ' ' | cut -c1-400))" >&2; fi
exit "$rc"
