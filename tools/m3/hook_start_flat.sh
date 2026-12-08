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
#   pair    THE PAIRED CLOCK (row m3-hook-start-flat-clock-is-paired, as m3-piece-5-clocks-are-paired did for
#           talk_turn_plan_flat.sh): the script stands TWO such vaults at once (itself with --stand <folder>, twice, in
#           the background): the OLD side is filled through the stages above, the NEW side holds the smallest stage's
#           fill; at each stage both come to rest, BOTH make the stage clock's runs above (each side's medians printed,
#           named, not judged: the old side's are the stage clock as it was, the new side's show the load's share at one
#           size), and then EVERY clocked call is made in both, pair after pair (tools/m3/paired_pass.py): the run of a
#           first hook start and a page of the room M3_PAIRS pairs (default 60; paired_steps, what the stage clock made
#           outside its clock made outside it), each part and the common word's find 100 pairs (paired_pass); a pair's
#           answers of different sizes are red ("SIZE DIFFERS").
# GREEN: at every stage the first start's and the page's paired ratios (old / new) are each within 1.5. Else one line a
# cost that grows: "GROWS: <call>: paired ratio <r> at <m> turns (<old> s at <m> turns, <new> s at <n>)". Every part's
# paired ratio is printed beside it ("part grows" when over 1.5), for the row's mend.
# With no M1_PROGRAM it builds this tree's program first (cargo).
#   [M1_PROGRAM=<oneiron>] [M3_STAGES=400,3000] [M3_NOTES=64,3000] [M3_PAIRS=60] bash tools/m3/hook_start_flat.sh [--keep] [--stand <folder>]
# One line a stage's fill, one a call at each stage, then the last line: "hook start flat: green: a first start and a
# page of the room take the same time in a year-old vault ..." or "hook start flat: red, <why>"; exit 0, 1, 2 (usage).
# M3 piece: 5
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd); m2=$(cd "$here/../m2" && pwd)
KEEP=""; STAND=""
while [ $# -gt 0 ]; do
  case "$1" in
    --keep) KEEP=--keep; shift ;;
    --stand) [ $# -ge 2 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }; STAND=$2; shift 2 ;;
    *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;;
  esac
done
set -- $KEEP
eval "$(sed -e '/^team_claim_dep() {/,$d' -e "s|^HERE=.*|HERE=$m2|" "$m2/team_claim_dep.sh")"
# shellcheck source=move_company_in.sh
. "$here/move_company_in.sh"
red() { echo "hook start flat: red, $1"; exit 1; }
build || red "$WHY"
# THE PAIRED CLOCK (row m3-hook-start-flat-clock-is-paired): with no --stand, this script stands TWO vaults at once, each by
# itself with --stand <folder> in the background (the old side and the new side), and the clock pairs every call in both.
if [ -z "$STAND" ]; then
  S=$T/sides; mkdir -p "$S/old" "$S/new"
  for side in old new; do
    M1_PROGRAM=$M1_PROGRAM bash "$0" --stand "$S/$side" > "$S/$side.log" 2>&1 &
    echo $! > "$S/$side.pid"
  done
  stop_sides() { touch "$S/old/stop" "$S/new/stop"; wait "$(cat "$S/old.pid")" "$(cat "$S/new.pid")" 2> /dev/null; }
  for i in $(seq 1 600); do
    [ -f "$S/old/ready" ] && [ -f "$S/new/ready" ] && break
    for side in old new; do kill -0 "$(cat "$S/$side.pid")" 2> /dev/null || { stop_sides; red "the $side vault did not stand: $(tail -n 2 "$S/$side.log" | tr '\n' ' ' | cut -c1-300)"; }; done
    sleep 1
  done
  [ -f "$S/old/ready" ] && [ -f "$S/new/ready" ] || { stop_sides; red "the two vaults did not stand in 600 s"; }
  grep -h '^move ' "$S/old.log" | sed 's/^/old side: /'; grep -h '^move ' "$S/new.log" | sed 's/^/new side: /'
  M3_OLD=$S/old M3_NEW=$S/new M3_M2=$m2 M3_HERE=$here M3_STAGES=${M3_STAGES:-400,3000} M3_NOTES=${M3_NOTES:-64,3000} \
    python3 -I "$here/hook_start_flat.py" 2> "$T/clock.err"; rc=$?
  stop_sides
  # THE JOINT (q161 (5)): what the check's standard error says at the end of a door's own start (the kit's MCP server's).
  echo "the check's standard error: $(grep -c 'oneiron hook: no room' "$T/clock.err") lines with 'oneiron hook: no room', $(grep -c "the end of the door's own start" "$T/clock.err") at the end of a door's own start, of $(wc -l < "$T/clock.err") lines"
  if [ "$rc" != 0 ] && [ -s "$T/clock.err" ]; then echo "(its standard error: $(tail -n 3 "$T/clock.err" | tr '\n' ' ' | cut -c1-400))" >&2; fi
  exit "$rc"
fi
need_a && need_pack notes && need_pack talk && need_b || red "$WHY"
PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
c=p1; w=alder; F=$T/folder-$c
mkdir -p "$F" || red "no folder for $c"
printf '# Handover of %s\nNEXT: fold the %s ledger and measure the margin notes.\n' "$c" "$w" > "$F/HANDOVER.md"
t0=$(date +%s.%N)
move_company_in "$c" "$F" > "$T/move.$c" 2>&1 || red "$c did not move in: $WHY $(first "$T/move.$c")"
secs=$(python3 -I -c "import sys; print('%.2f' % (float(sys.argv[2]) - float(sys.argv[1])))" "$t0" "$(date +%s.%N)")
python3 -I -c 'import json, sys; print(json.dumps(dict(zip(["name", "word", "person", "place", "room", "handover", "folder"], sys.argv[1:]))))' \
  "$c" "$w" "$LEAD" "$COMPANY" "$ROOM" "$HANDOVER" "$F" > "$T/company.json"
echo "move $c: green in ${secs} s (room ${ROOM:0:12}, lead ${LEAD:0:12})"
# One side of the paired clock: the company and its door for the clock, then this vault stands until it is told to stop.
cp "$T/company.json" "$STAND/company.json" && echo "$DOOR_A" > "$STAND/door" && touch "$STAND/ready"
for i in $(seq 1 3600); do [ -f "$STAND/stop" ] && exit 0; sleep 1; done
exit 0
