#!/usr/bin/env bash
# notes_find_flat.sh: A SEARCH OF NOTES IN A VAULT OF MANY NOTES TAKES THE TIME IT TAKES IN A NEW ONE (row
# m3-notes-find-flat-in-old-vault; the owner's line 1, usable; q111 of m3-notes-reads-flat-in-old-vault measured a recall,
# notes.find through the kit, at 0.022 s at 0 and 0.153 s at 6000 notes). Its OWN throwaway vault on A (this machine) and
# B (a second host on this machine; no ssh), made and removed: no unit, no lane or trial folder, no lead started, no
# model, no key printed. The move, the fill and the kit's calls are those of tools/m3/notes_reads_flat.sh.
#   move    one fixture company (n1) moves in by the one command (tools/m3/move_company_in.sh), its kit written into
#           its folder;
#   own     the lead, by its kit's key, writes 4 notes of its own held for it alone (level writer_only), one of them
#           with a word no other note has (quillon);
#   fill    its place is filled in stages (M3_STAGES, default 0,2000,6000 notes; a stage under 96 holds 96): of each
#           12 notes 4 held (writer_only, the Owner's: a second writer's held notes, never the lead's to read, the
#           holders term), the 8 others the lead's to read; EVERY note has the word alder; the first 96 notes hold
#           the plain word marrow, 12 of them the lead reads, and no later note; every note an act of the Owner
#           through A's door by the door's own batch (`calls`, 50 acts a request);
#   clock   at each stage the lead makes three recalls through its kit's MCP server (notes_find, count 8): the plain
#           word (marrow), the word in every note (alder), and the word only its own held note answers (quillon);
#           five runs a recall, every time and answer size printed, the median counted; the host's 1-minute load
#           printed at each stage.
# GREEN: at the largest stage the plain recall's and the own recall's medians are within 1.5 times their medians at the
# smallest, each recall gives the lead the same number of notes at every stage, no answer gives the lead a held note of the Owner, and the own
# recall gives the lead its own held note. Else one line a cost that grows ("GROWS: <recall>: <small> s at <n> notes,
# <large> s at <m>") or a size that differs ("SIZE DIFFERS: ..."). With no M1_PROGRAM it builds this tree's program
# first (cargo). OPEN (q137): the word in every note is measured and printed at every stage with its ratio on a line
# that begins OPEN and names row m3-find-common-word-flat-after-a-write, whose bound it is; it is not held to 1.5 here.
#   [M1_PROGRAM=<oneiron>] [M3_STAGES=0,2000,6000] bash tools/m3/notes_find_flat.sh [--keep]
# One line a stage's fill, one a recall at each stage, then the last line: "notes find flat: green: notes are found
# in an old vault in the time of a new one ..." or "notes find flat: red, <why>"; exit 0, 1, 2 (usage).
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
red() { echo "notes find flat: red, $1"; exit 1; }
build || red "$WHY"
need_a && need_pack notes && need_pack talk && need_b || red "$WHY"
PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
export M3_T=$T M3_PA=$PA M3_DOOR_A=$DOOR_A M3_M2=$m2 M3_HERE=$here M3_STAGES=${M3_STAGES:-0,2000,6000}
c=n1; F=$T/folder-$c
mkdir -p "$F" || red "no folder for $c"
printf '# Charter of %s\nKeep the alder ledger; answer the Owner in the room.\n' "$c" > "$F/CHARTER.md"
printf '# Handover of %s\nNEXT: fold the alder ledger, page 1, and measure the margin notes.\n' "$c" > "$F/HANDOVER.md"
t0=$(date +%s.%N)
move_company_in "$c" "$F" > "$T/move.$c" 2>&1 || red "$c did not move in: $WHY $(first "$T/move.$c")"
secs=$(python3 -I -c "import sys; print('%.2f' % (float(sys.argv[2]) - float(sys.argv[1])))" "$t0" "$(date +%s.%N)")
python3 -I -c 'import json, sys; print(json.dumps(dict(zip(["name", "word", "person", "place", "room", "handover", "folder"], sys.argv[1:]))))' \
  "$c" alder "$LEAD" "$COMPANY" "$ROOM" "$HANDOVER" "$F" >> "$T/companies.jsonl"
echo "move $c: green in ${secs} s (room ${ROOM:0:12}, lead ${LEAD:0:12})"
python3 -I "$here/notes_find_flat.py" 2> "$T/clock.err"; rc=$?
if [ "$rc" != 0 ] && [ -s "$T/clock.err" ]; then echo "(its standard error: $(tail -n 3 "$T/clock.err" | tr '\n' ' ' | cut -c1-400))" >&2; fi
exit "$rc"
