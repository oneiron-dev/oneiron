#!/usr/bin/env bash
# talk_turn_plan_flat.sh: A TURN POSTED IN A ROOM OF MANY TURNS TAKES THE TIME OF ONE POSTED IN A NEW ROOM (row
# m3-talk-turn-plan-flat-in-old-vault; the owner's line 1, usable; q107 of m3-year-old-vault-answers-in-time measured
# talk.turn.post's body at 98 ms at 2000 acts, its turn plan reading the room whole). Its OWN throwaway vault on A (this
# machine) and B (a second host on this machine; no ssh; one company's room, so one replica's work counts), made and
# removed: no unit, no lane or trial folder, no lead started, no model, no key printed.
#   move    one fixture company (p1) moves in by the one command (tools/m3/move_company_in.sh), its kit in its folder;
#   fill    its ONE room is filled in stages (M3_STAGES, default 0,2000,6000 turns): THE FASTEST HONEST WAY: the Owner's
#           posts on the room's trunk through A's door, each on the head the one before gave (a turn names its head,
#           so one request a turn), each a commit the host hands over to B as any other;
#   clock   at each stage the lead times, through its kit as a lead makes them, a hook end (hook line 2: the turn its
#           hook start opened, posted on) and a page of the room (talk_read_room through the kit's MCP server, 64
#           turns); five runs a call after one warm-up run (printed, not counted), every time printed, the median
#           counted, and the host's 1-minute load printed at each stage. ONE SIZE AT EVERY STAGE (row
#           m3-room-page-flat-in-a-long-room): the first stage already holds one full page (64 turns of the fill's kind,
#           written before its measure); each timed answer's count of turns and bytes is printed, and a stage whose
#           counts differ from the first stage's is red: "answers of different sizes".
#   pair    THE PAIRED CLOCK (row m3-piece-5-clocks-are-paired): the script stands TWO such vaults at once (itself with
#           --stand <folder>, twice, in the background): the OLD side is filled through the stages above (each stage's
#           medians printed, named, not judged), the NEW side holds the smallest stage's one full page; both wait until
#           at rest (A's commit held still 5 s: the carriage to B done; the wait printed); then each call is made in
#           both, pair after pair (tools/m3/paired_pass.py): hook end M3_PAIRS pairs (default 60; it writes, its hook
#           start made before each, outside the clock), a page of the room 100 pairs; a pair's answers of different
#           sizes are red ("SIZE DIFFERS").
# GREEN: each call's paired ratio (old / new) is within 1.5, the bound unchanged. Else one line a cost that grows:
# "GROWS: <call>: paired ratio <r> (<old> s at <m> turns, <new> s at <n>)".
# With no M1_PROGRAM it builds this tree's program first (cargo).
#   [M1_PROGRAM=<oneiron>] [M3_STAGES=0,2000,6000] [M3_PAIRS=60] bash tools/m3/talk_turn_plan_flat.sh [--keep] [--stand <folder>]
# One line a stage's fill, one a call at each stage, then the last line: "talk turn plan flat: green: a turn posted in
# an old room takes the time of one in a new room ..." or "talk turn plan flat: red, <why>"; exit 0, 1, 2 (usage).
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
red() { echo "talk turn plan flat: red, $1"; exit 1; }
build || red "$WHY"
# THE PAIRED CLOCK (row m3-piece-5-clocks-are-paired): with no --stand, this script stands TWO vaults at once, each by
# itself with --stand <folder> in the background (the old side and the new side), and the clock pairs one call in both.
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
  M3_OLD=$S/old M3_NEW=$S/new M3_M2=$m2 M3_HERE=$here M3_STAGES=${M3_STAGES:-0,2000,6000} python3 -I "$here/talk_turn_plan_flat.py" 2> "$T/clock.err"; rc=$?
  stop_sides
  if [ "$rc" != 0 ] && [ -s "$T/clock.err" ]; then echo "(its standard error: $(tail -n 3 "$T/clock.err" | tr '\n' ' ' | cut -c1-400))" >&2; fi
  exit "$rc"
fi
need_a && need_pack notes && need_pack talk && need_b || red "$WHY"
PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
export M3_T=$T M3_PA=$PA M3_DOOR_A=$DOOR_A M3_M2=$m2 M3_HERE=$here M3_STAGES=${M3_STAGES:-0,2000,6000}
c=p1; w=alder; F=$T/folder-$c
mkdir -p "$F" || red "no folder for $c"
printf '# Handover of %s\nNEXT: fold the %s ledger and measure the margin notes.\n' "$c" "$w" > "$F/HANDOVER.md"
t0=$(date +%s.%N)
move_company_in "$c" "$F" > "$T/move.$c" 2>&1 || red "$c did not move in: $WHY $(first "$T/move.$c")"
secs=$(python3 -I -c "import sys; print('%.2f' % (float(sys.argv[2]) - float(sys.argv[1])))" "$t0" "$(date +%s.%N)")
python3 -I -c 'import json, sys; print(json.dumps(dict(zip(["name", "word", "person", "place", "room", "handover", "folder"], sys.argv[1:]))))' \
  "$c" "$w" "$LEAD" "$COMPANY" "$ROOM" "$HANDOVER" "$F" > "$T/company.json"
echo "move $c: green in ${secs} s (room ${ROOM:0:12}, lead ${LEAD:0:12})"
if [ -n "$STAND" ]; then
  # One side of the paired clock: the company and its door for the clock, then this vault stands until it is told to stop.
  cp "$T/company.json" "$STAND/company.json" && echo "$DOOR_A" > "$STAND/door" && touch "$STAND/ready"
  for i in $(seq 1 3600); do [ -f "$STAND/stop" ] && exit 0; sleep 1; done
  exit 0
fi
python3 -I "$here/talk_turn_plan_flat.py" 2> "$T/clock.err"; rc=$?
if [ "$rc" != 0 ] && [ -s "$T/clock.err" ]; then echo "(its standard error: $(tail -n 3 "$T/clock.err" | tr '\n' ' ' | cut -c1-400))" >&2; fi
exit "$rc"
