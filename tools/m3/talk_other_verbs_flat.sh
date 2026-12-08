#!/usr/bin/env bash
# talk_other_verbs_flat.sh: EVERY VERB OF TALK IN A ROOM OF MANY TURNS TAKES THE TIME IT TAKES IN A NEW ROOM (row
# m3-talk-other-verbs-flat-in-old-vault; the owner's line 1, usable; q110 of m3-talk-turn-plan-flat-in-old-vault named what
# still read the room whole after a plain post read by the index). Its OWN throwaway vault on A (this machine) and B (a
# second host on this machine; no ssh; one company's room, so one replica's work counts), made and removed: no unit, no
# lane or trial folder, no lead started, no model, no key printed. The fill and the timing are those of
# tools/m3/talk_turn_plan_flat.sh.
#   move    one fixture company (p1) moves in by the one command (tools/m3/move_company_in.sh), its kit in its folder;
#   fill    its ONE room is filled in stages (M3_STAGES, default 0,2000,6000 turns), the fastest honest way: the Owner's
#           posts on the room's trunk through A's door, each on the head the one before gave (one request a turn);
#   place   at each stage the Owner posts the same few turns on top: a trunk turn B with a thread of three replies, and
#           an ask A on B addressed to the lead; so each call's answer has the same size at every stage;
#   clock   the lead, through its kit's MCP server as a lead calls it, makes each call: the writes first (an answer to
#           the ask in its thread, a post in a thread, a post with a quote, talk.session.close, a post once_for a
#           turn, talk.head.move), then the rest (talk.turn.ask_again, a retry, the thread, replies, span and turn
#           models reads); five runs a call after one warm-up run (printed, not counted), the median counted, each
#           answer's size printed (red when it differs between stages), the host's 1-minute load at each stage.
#   pair    THE PAIRED CLOCK (row m3-piece-5-clocks-are-paired): the script stands TWO such vaults at once (itself with
#           --stand <folder>, twice, in the background): the OLD side is filled through the stages above and measured at
#           each as above (each stage's medians printed, named, not judged), the NEW side stays at the smallest stage;
#           both wait until at rest (A's commit held still 5 s: the carriage to B done; the wait printed); one fixture is
#           placed on each, then both sides' runs go in lockstep, each call made on both back to back, old first in an
#           even run, new first in an odd one (tools/m3/paired_pass.py, paired_steps): M3_PAIRS runs (default 60) after
#           two warm-up runs; a call whose answers differ in size between the sides is red ("SIZE DIFFERS").
# GREEN: each call's paired ratio (old / new) is within 1.5, the bound unchanged. Else one line a cost that grows:
# "GROWS: <call>: paired ratio <r> (<old> s at <m> turns, <new> s at <n>)".
# With no M1_PROGRAM it builds this tree's program first (cargo).
#   [M1_PROGRAM=<oneiron>] [M3_STAGES=0,2000,6000] [M3_PAIRS=60] bash tools/m3/talk_other_verbs_flat.sh [--keep] [--stand <folder>]
# One line a stage's fill, one a call at each stage, then the last line: "talk other verbs flat: green: every verb of
# Talk takes in an old room the time it takes in a new one ..." or "talk other verbs flat: red, <why>"; exit 0, 1, 2.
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
red() { echo "talk other verbs flat: red, $1"; exit 1; }
build || red "$WHY"
# THE PAIRED CLOCK (row m3-piece-5-clocks-are-paired): with no --stand, this script stands TWO vaults at once, each by
# itself with --stand <folder> in the background (the old side and the new side), and the clock pairs each call in both.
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
  M3_OLD=$S/old M3_NEW=$S/new M3_M2=$m2 M3_HERE=$here M3_STAGES=${M3_STAGES:-0,2000,6000} python3 -I "$here/talk_other_verbs_flat.py" 2> "$T/clock.err"; rc=$?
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
python3 -I "$here/talk_other_verbs_flat.py" 2> "$T/clock.err"; rc=$?
if [ "$rc" != 0 ] && [ -s "$T/clock.err" ]; then echo "(its standard error: $(tail -n 3 "$T/clock.err" | tr '\n' ' ' | cut -c1-400))" >&2; fi
exit "$rc"
