#!/usr/bin/env bash
# hook_reads_flat_with_companies.sh: A HOOK READS THE SAME ROWS HOWEVER MANY COMPANIES ARRIVED LATER (row
# m3-hook-reads-flat-with-the-companies; the owner's line 1: move the rest in). Its OWN throwaway vault on A (this machine)
# and B (a second host on this machine; no ssh), made and removed: no unit, no lane or trial folder, no lead started, no
# model, no key printed. Host A runs with ONEIRON_TURN_TRACE, so each read at its door prints the rows it read.
#   move    the fixture companies of tools/m3/ten_companies.sh (c01 on, each a word of its own) move in one after another
#           by the one command (tools/m3/move_company_in.sh), each with its handover, then play the same three scripted
#           turns with the kit's own lines alone, then fill their room to the same small number of turns (M3_TURNS, 72:
#           over the 64 a hook start pages); before each stage c01 makes one hook start and end of its own (not
#           measured) and posts 64 turns more, so the page its hook start reads, and its newest kept turn just behind
#           it, stand alike at every stage (the measures of a stage add turns; before the stage of 3, c01 makes the
#           tries of a stage once, not measured, so that its room stands there as after a stage);
#   stages  with 3, 6 and 12 companies in the vault, and once more after 30 bare seats attached beside (each its own
#           place and room by tools/m2/attach.sh, no content): c01's hook start and hook end, 3 tries, and the rows host
#           A read for each read of each hook (the least of the 3), printed;
#   judge   every talk.read.room a hook makes (start and end) at most 5 rows above its stage of 3 at every later stage
#           (pre-registered by the row); each other read flat by the same bound, or ONE line "LACKS: <read> grows with
#           the companies: <numbers>; its cause: <cause>".
# With no M1_PROGRAM it builds this tree's program first (cargo).
#   [M1_PROGRAM=<oneiron>] [M3_TURNS=<turns a room>] bash tools/m3/hook_reads_flat_with_companies.sh [--keep]
# One line a case, then the last line: "hook reads flat with the companies: green: ... <n> LACKS lines" or "hook reads
# flat with the companies: red, <first unexpected answer>"; exit 0, 1, 2 (usage).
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
export ONEIRON_TURN_TRACE=1
eval "$(sed -e '/^team_claim_dep() {/,$d' -e "s|^HERE=.*|HERE=$m2|" "$m2/team_claim_dep.sh")"
# shellcheck source=move_company_in.sh
. "$here/move_company_in.sh"
red() { echo "hook reads flat with the companies: red, $1"; exit 1; }
t0=$(date +%s)
build || red "$WHY"
need_a && need_pack notes && need_pack talk && need_b || red "$WHY"
PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
WORDS=(alder birch cedar damson elder fennel ginkgo hazel juniper larch maple nutmeg)
TURNS=${M3_TURNS:-72}
export M3_T=$T M3_PA=$PA M3_DOOR_A=$DOOR_A M3_M2=$m2 M3_FILL=$TURNS M3_LOG=$T/a.run.log
for i in $(seq 1 12); do
  c=$(printf 'c%02d' "$i"); w=${WORDS[$((i - 1))]}; F=$T/folder-$c
  mkdir -p "$F" || red "no folder for $c"
  printf '# Handover of %s\nNEXT: fold the %s ledger, page %d, and measure the margin notes.\nOpen: the %s column of page %d.\n' "$c" "$w" "$i" "$w" "$((i + 2))" > "$F/HANDOVER.md"
  move_company_in "$c" "$F" > "$T/move.$c" 2>&1 || red "$c did not move in: $WHY $(first "$T/move.$c")"
  python3 -I -c 'import json, sys; print(json.dumps(dict(zip(["name", "word", "person", "place", "room", "handover", "folder"], sys.argv[1:]))))' \
    "$c" "$w" "$LEAD" "$COMPANY" "$ROOM" "$HANDOVER" "$F" >> "$T/companies.jsonl"
  python3 -I "$here/ten_companies.py" turns "$c" > "$T/turns.$c" 2> "$T/turns.$c.err" || red "$c's turns: $(tail -n 1 "$T/turns.$c" | sed 's/^red: //') $(first "$T/turns.$c.err")"
  python3 -I "$here/hook_reads_flat_with_companies.py" fill "$c" "$TURNS" > "$T/fill.$c" 2> "$T/fill.$c.err" || red "$c's fill: $(tail -n 1 "$T/fill.$c") $(first "$T/fill.$c.err")"
  echo "move $c: green (place ${COMPANY:0:24}, room ${ROOM:0:12}; three turns through the kit; $(tail -n 1 "$T/fill.$c" | sed 's/^fill [^:]*: //'))"
  if [ "$i" = 3 ]; then
    python3 -I "$here/hook_reads_flat_with_companies.py" prime "$i companies" 2> "$T/prime.err" || red "c01's tries before the stage of 3 $(first "$T/prime.err")"
  fi
  if [ "$i" = 3 ] || [ "$i" = 6 ] || [ "$i" = 12 ]; then
    python3 -I "$here/hook_reads_flat_with_companies.py" stage "$i companies" 2> "$T/stage.$i.err" || red "the stage of $i companies $(first "$T/stage.$i.err")"
  fi
done
for i in $(seq 1 30); do
  s=$(printf 'seat%02d' "$i")
  { attach "$s" && attached "$s"; } > "$T/attach.$s" 2>&1 || red "the bare seat $s was not attached: $WHY $(first "$T/attach.$s")"
done
echo "bare seats: 30 attached beside (each its own place and room, no content)"
python3 -I "$here/hook_reads_flat_with_companies.py" stage "12 companies and 30 bare seats" 2> "$T/stage.bare.err" || red "the stage of the bare seats $(first "$T/stage.bare.err")"
echo "time: $(( $(date +%s) - t0 )) s in all"
python3 -I "$here/hook_reads_flat_with_companies.py" judge
