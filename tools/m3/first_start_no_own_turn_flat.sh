#!/usr/bin/env bash
# first_start_no_own_turn_flat.sh: A FIRST START WITH NO TURN OF ITS OWN ON THE NEWEST PAGE DOES NOT READ THE WHOLE ROOM
# BACK (row m3-first-start-reads-no-whole-room-back; the owner's lines 1 and 4: a moved-in lead or resident begins every
# session in a long carried room with this start; q153 (1) measured 0.34 to 0.96 s at 400 turns and 1.36 to 2.58 s at
# 3000, 25 to 50 ms a page read back, at EVERY first start until the person has one Complete turn).
# Its OWN throwaway vaults on A (this machine) and B (a second host on this machine; no ssh), made and removed: no unit,
# no lane or trial folder, no lead started, no model, no key printed.
#   move    in each vault two fixture companies move in by the one command (tools/m3/move_company_in.sh), each its
#           room and its lead: p1's lead is person (a), with no Complete turn in its room; p2's lead is person (b),
#           whose one hook start and end, made before any fill, is its newest Complete turn, on its room's OLDEST page;
#   fill    each room by the Owner's posts on its trunk through A's door, one request a turn on the head the one before
#           gave (the fill of tools/m3/talk_turn_plan_flat.sh); before each stage's clock BOTH sides take one page (64) of
#           fresh turns of the Owner's, as the starts' own opened turns crowd the newest page (answers of one size);
#   pair    THE PAIRED CLOCK (tools/m3/paired_pass.py): the script stands TWO such vaults at once (itself with --stand
#           <folder>, twice, in the background). The NEW side's rooms hold 400 turns. At stage 400 the OLD side's rooms
#           hold 400 too, at stage 3000 they hold 3000; both sides at rest (A's commit held still 5 s) before each
#           stage's clock. At each stage, for each person, a session's FIRST hook start (hook line 1 of its kit, a session
#           of its own each time, as a harness names one; no end, so the person never gets a Complete turn on the newest
#           page) is made in both, pair after pair: M3_PAIRS pairs (default 30) after 3 warm pairs (printed, not counted:
#           the first start after a fill reads the pages the fill wrote, once). ANSWERS OF ONE SIZE: each start's
#           lines (its recall) are counted, and a pair whose counts differ is red ("SIZE DIFFERS").
#   answer  (c), on the old side at 3000 turns: p1's lead asks the Owner (tools/m3/company_asks.sh ask), the Owner
#           answers it (company_asks.sh answer), 70 more turns of the Owner's follow (the answer then stands on an OLDER
#           page than the newest), and the lead's next first start shows that answer ("the answer to your ask <id>").
# GREEN: each person's first start's paired ratio (old / new) within 1.5 at both stages, and the old-page answer
# arrives. Else one line a cost that grows ("GROWS: <person>: paired ratio <r> at <n> turns ...") or what was not shown.
# With no M1_PROGRAM it builds this tree's program first (cargo).
#   [M1_PROGRAM=<oneiron>] [M3_STAGES=400,3000] [M3_PAIRS=30] bash tools/m3/first_start_no_own_turn_flat.sh [--keep] [--stand <folder>]
# One line a fill, one a paired call at each stage, one for the answer, then the last line: "first start no own turn
# flat: all green: ..." or "first start no own turn flat: red, <why>"; exit 0, 1, 2 (usage).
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
red() { echo "first start no own turn flat: red, $1"; exit 1; }
build || red "$WHY"
if [ -z "$STAND" ]; then
  S=$T/sides; mkdir -p "$S/old" "$S/new"
  for side in old new; do
    M1_PROGRAM=$M1_PROGRAM bash "$0" --stand "$S/$side" > "$S/$side.log" 2>&1 &
    echo $! > "$S/$side.pid"
  done
  stop_sides() { touch "$S/old/stop" "$S/new/stop"; wait "$(cat "$S/old.pid")" "$(cat "$S/new.pid")" 2> /dev/null; }
  for i in $(seq 1 900); do
    [ -f "$S/old/ready" ] && [ -f "$S/new/ready" ] && break
    for side in old new; do kill -0 "$(cat "$S/$side.pid")" 2> /dev/null || { stop_sides; red "the $side vault did not stand: $(tail -n 2 "$S/$side.log" | tr '\n' ' ' | cut -c1-300)"; }; done
    sleep 1
  done
  [ -f "$S/old/ready" ] && [ -f "$S/new/ready" ] || { stop_sides; red "the two vaults did not stand in 900 s"; }
  grep -h '^move ' "$S/old.log" | sed 's/^/old side: /'; grep -h '^move ' "$S/new.log" | sed 's/^/new side: /'
  M3_OLD=$S/old M3_NEW=$S/new M3_M2=$m2 M3_HERE=$here M3_STAGES=${M3_STAGES:-400,3000} python3 -I "$here/first_start_no_own_turn_flat.py" 2> "$T/clock.err"; rc=$?
  stop_sides
  if [ "$rc" != 0 ] && [ -s "$T/clock.err" ]; then echo "(its standard error: $(tail -n 3 "$T/clock.err" | tr '\n' ' ' | cut -c1-400))" >&2; fi
  exit "$rc"
fi
need_a && need_pack notes && need_pack talk && need_b || red "$WHY"
PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
for c in p1 p2; do
  w=alder; [ "$c" = p2 ] && w=birch
  F=$T/folder-$c
  mkdir -p "$F" || red "no folder for $c"
  printf '# Handover of %s\nNEXT: fold the %s ledger and measure the margin notes.\n' "$c" "$w" > "$F/HANDOVER.md"
  t0=$(date +%s.%N)
  move_company_in "$c" "$F" > "$T/move.$c" 2>&1 || red "$c did not move in: $WHY $(first "$T/move.$c")"
  secs=$(python3 -I -c "import sys; print('%.2f' % (float(sys.argv[2]) - float(sys.argv[1])))" "$t0" "$(date +%s.%N)")
  python3 -I -c 'import json, sys; print(json.dumps(dict(zip(["name", "word", "person", "place", "room", "handover", "folder", "key"], sys.argv[1:]))))' \
    "$c" "$w" "$LEAD" "$COMPANY" "$ROOM" "$HANDOVER" "$F" "$FA/lead-$c" > "$STAND/company-$c.json"
  echo "move $c: green in ${secs} s (room ${ROOM:0:12}, lead ${LEAD:0:12})"
done
# One side of the paired clock: its companies, its doors, its Owner and program, then it stands until told to stop.
echo "$DOOR_A" > "$STAND/door" && echo "$SEAT_A" > "$STAND/seat" && echo "$OWNER" > "$STAND/owner" && echo "$PA" > "$STAND/program" && touch "$STAND/ready"
for i in $(seq 1 3600); do [ -f "$STAND/stop" ] && exit 0; sleep 1; done
exit 0
