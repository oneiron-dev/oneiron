#!/usr/bin/env bash
# ten_companies.sh: TEN COMPANIES LIVE IN ONE VAULT, APART, AND THE HOOKS IN TIME (row m3-ten-companies-one-vault; the
# owner's line 1: move the rest in). Its OWN throwaway vault on A (this machine) and B (a second host on this machine; no
# ssh), made and removed: no unit, no lane or trial folder, no lead started, no model, no key printed.
#   move    ten fixture companies (c01 to c10, each a word of its own) move in one after another by the one command
#           (tools/m3/move_company_in.sh), each with a handover (HANDOVER.md, carried in as the lead's first note);
#   turns   each plays three scripted turns with its kit's own lines alone (hook line 1, the kit's MCP server, hook line
#           2): turn 1 a decision and a result, turn 2 one held note (level writer_only) and one post to the Owner, turn 3
#           a hook start that recalls the handover and the notes;
#   fill    the vault is filled to 500 turns a company by the product's own acts (talk_turn_post through each kit's MCP
#           server, ten at once), fewer only when the fill would pass 10 minutes: then it prints how many;
#   recall  for every company, hook line 1 with every company's word in the task: it shows its own room, handover and
#           notes, and not one id, word or name of another company;
#   reads   every lead, through its kit's MCP server, reads every other company's room, thread, notes, held note and
#           handover by each read the kit offers (at the other's place and at its own): each is refused, by its name;
#   posts   each lead's post stands in its own room only (the Owner reads all ten rooms), and a post into another's room is
#           refused by its name (ONE ROOM A PLACE: how the Gate finds a destination is not changed);
#   rows    at 5 and at 10 companies (before the fill), the rows the host on A hands out around one hook start and one
#           hook end of c01 and of the newest company (the door's rows_read, the least of 3 interleaved tries), and for
#           each read a hook start makes, one by one: every call whose rows rise for c01 from 5 to 10 companies prints
#           ONE line "LACKS: <call> grows with the companies: <numbers>" (the spread between two companies at one size is
#           no rise; a LACKS line is the look's row, not a red);
#   clock   on the filled vault, c01 and c10 at the same fill, 5 interleaved rounds: c10's median hook start and hook end
#           each end within the kit's own hook time limit (the timeout of its hooks) and within twice c01's; every time
#           measured is printed (c01's on the empty vault too, not judged).
# With no M1_PROGRAM it builds this tree's program first (cargo).
#   [M1_PROGRAM=<oneiron>] [M3_FILL=<turns a company>] bash tools/m3/ten_companies.sh [--keep]
# One line a case, then the last line: "ten companies: green: ten companies share one vault apart and in time (...);
# <n> LACKS lines" or "ten companies: red, <first unexpected answer>"; exit 0, 1, 2 (usage).
# M3 piece: none until the GO (then piece 5: the look adds its line)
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
red() { echo "ten companies: red, $1"; exit 1; }
build || red "$WHY"
need_a && need_pack notes && need_pack talk && need_b || red "$WHY"
PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
WORDS=(alder birch cedar damson elder fennel ginkgo hazel juniper larch)
FILL=${M3_FILL:-500}
export M3_T=$T M3_PA=$PA M3_DOOR_A=$DOOR_A M3_M2=$m2 M3_FILL=$FILL
LIMIT=""
for i in $(seq 1 10); do
  c=$(printf 'c%02d' "$i"); w=${WORDS[$((i - 1))]}; F=$T/folder-$c
  mkdir -p "$F" || red "no folder for $c"
  printf '# Handover of %s\nNEXT: fold the %s ledger, page %d, and measure the margin notes.\nOpen: the %s column of page %d.\n' "$c" "$w" "$i" "$w" "$((i + 2))" > "$F/HANDOVER.md"
  t0=$(date +%s.%N)
  move_company_in "$c" "$F" > "$T/move.$c" 2>&1 || red "$c did not move in: $WHY $(first "$T/move.$c")"
  [ -n "$HANDOVER" ] && grep -q "^the handover HANDOVER.md: carried in as the lead's first note $HANDOVER" "$T/move.$c" || red "$c's move carried no handover in: $(first "$T/move.$c")"
  secs=$(python3 -I -c "import sys; print('%.2f' % (float(sys.argv[2]) - float(sys.argv[1])))" "$t0" "$(date +%s.%N)")
  if [ -z "$LIMIT" ]; then
    LIMIT=$(HARNESS=antigravity kit "$c" 2> /dev/null | grep -o '"timeout": *[0-9]*' | head -n 1 | grep -o '[0-9]*$')
    [ -n "$LIMIT" ] || red "the kit names no hook time limit (the timeout of its hooks)"
  fi
  python3 -I -c 'import json, sys; print(json.dumps(dict(zip(["name", "word", "person", "place", "room", "handover", "folder"], sys.argv[1:]))))' \
    "$c" "$w" "$LEAD" "$COMPANY" "$ROOM" "$HANDOVER" "$F" >> "$T/companies.jsonl"
  echo "move $c: green in ${secs} s (place ${COMPANY:0:40}, room ${ROOM:0:12}, lead ${LEAD:0:12}; HANDOVER.md the lead's first note ${HANDOVER:0:12})"
  python3 -I "$here/ten_companies.py" turns "$c" > "$T/turns.$c" 2> "$T/turns.$c.err"; rc=$?
  cat "$T/turns.$c"
  [ "$rc" = 0 ] || red "$c's turns: $(tail -n 1 "$T/turns.$c" | sed 's/^red: //') $(first "$T/turns.$c.err")"
  if [ "$i" = 5 ] || [ "$i" = 10 ]; then
    python3 -I "$here/ten_companies.py" rows "$i" > "$T/rows.$i" 2> "$T/rows.$i.err"; rc=$?
    cat "$T/rows.$i"
    [ "$rc" = 0 ] || red "the rows at $i companies: $(tail -n 1 "$T/rows.$i" | sed 's/^red: //') $(first "$T/rows.$i.err")"
  fi
done
echo "limit: the kit's own hook time limit is ${LIMIT} s (the timeout of its hooks)"
export M3_LIMIT=$LIMIT
python3 -I "$here/ten_companies.py" after 2> "$T/after.err"; rc=$?
if [ "$rc" != 0 ] && [ -s "$T/after.err" ]; then echo "(its standard error: $(first "$T/after.err"))" >&2; fi
exit "$rc"
