#!/usr/bin/env bash
# write_flat_in_old_vault.sh: A WRITE COSTS AN OLD VAULT WHAT IT COSTS A NEW ONE, in time, disk and memory (row
# m3-write-flat-in-old-vault; the owner's line 1, usable: every lead and every builder inside writes all day, and the
# lane's own vault grows with every row; q165: filling the year-old check's vault toward 20000 acts took 417 s at one head
# and had not ended after 45 min at a later one, the vault's process near one core and 7.3 GB of RSS over 2.1 GB of data).
# Its OWN throwaway vaults on A (this machine) and B (a second host on this machine; no ssh), made and removed: no unit,
# no lane or trial folder, no lead started, no model, no key printed.
#   stand   TWO vaults at once (this script with --stand <folder>, twice, in the background), one fixture company (w1)
#           moved into each by the one command (tools/m3/move_company_in.sh), its kit in its folder; B carries each;
#   fill    the NEW side holds the small stage: 400 turns of the room and 64 notes of each kind written (an observation,
#           a decision, a held note); the OLD side is filled to M3_ACTS acts (default 20000) in the mix of the year-old
#           check (tools/m3/year_old_vault.py): of each 20 acts, 7 turns of the room (the Owner's posts on its trunk),
#           1 post (the lead's ask to the Owner through its kit's MCP server), 8 notes and 4 held notes (writer_only);
#           the Owner's acts by A's door (`calls`, notes 50 a request, a turn a request on the head the one before gave).
#           EVERY 2000 ACTS one line: the slice's seconds, the vault's data bytes on A (its data folder) and the RSS of A's
#           vault process; the fill ends with "GROWS: the RSS ..." and the check is red if that RSS passes 10 GB;
#   rest    both vaults come to rest before the clock (q115): A's commit number held still 5 s, at most 600 s;
#   pair    THE PAIRED CLOCK (tools/m3/PIECE-5-CLOCKS.md; tools/m3/paired_pass.py, paired_steps): the writes of a working
#           day, each made on both sides in turn, M3_PAIRS runs (default 60) after 2 warm runs: a turn posted (the
#           Owner's, by the door), a note written, a held note written, a post (the lead's ask through its kit), a task
#           taken and done (tasks.take and tasks.finish by the Owner; its tasks.create made first, outside the clock).
#           Answers of one size: a pair whose answers differ in size is red ("SIZE DIFFERS").
# GREEN: every write's paired ratio (old / new, the median of the pairs) within BOUND 1.5. Else one line a write over it:
# "GROWS: <write>: paired ratio <r> (<old> s at <n> acts, <new> s at the small stage)". The data bytes and the RSS of
# both sides are printed beside the times, not judged (beyond the 10 GB line).
# With no M1_PROGRAM it builds this tree's program first (cargo).
#   [M1_PROGRAM=<oneiron>] [M3_ACTS=20000] [M3_PAIRS=60] bash tools/m3/write_flat_in_old_vault.sh [--keep] [--stand <folder>]
# One line a 2000 acts of the fill, one a write, then the last line: "write flat in old vault: green: a write costs an
# old vault what it costs a new one ..." or "write flat in old vault: red, <why>"; exit 0, 1, 2 (usage).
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
red() { echo "write flat in old vault: red, $1"; exit 1; }
build || red "$WHY"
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
  M3_OLD=$S/old M3_NEW=$S/new M3_M2=$m2 M3_HERE=$here M3_ACTS=${M3_ACTS:-20000} M3_PAIRS=${M3_PAIRS:-60} \
    python3 -I "$here/write_flat_in_old_vault.py" 2> "$T/clock.err"; rc=$?
  stop_sides
  if [ "$rc" != 0 ] && [ -s "$T/clock.err" ]; then echo "(its standard error: $(tail -n 3 "$T/clock.err" | tr '\n' ' ' | cut -c1-400))" >&2; fi
  exit "$rc"
fi
need_a && need_pack notes && need_pack talk && need_pack tasks && need_b || red "$WHY"
PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
c=w1; w=alder; F=$T/folder-$c
mkdir -p "$F" || red "no folder for $c"
printf '# Handover of %s\nNEXT: fold the %s ledger and measure the margin notes.\n' "$c" "$w" > "$F/HANDOVER.md"
t0=$(date +%s.%N)
move_company_in "$c" "$F" > "$T/move.$c" 2>&1 || red "$c did not move in: $WHY $(first "$T/move.$c")"
secs=$(python3 -I -c "import sys; print('%.2f' % (float(sys.argv[2]) - float(sys.argv[1])))" "$t0" "$(date +%s.%N)")
python3 -I -c 'import json, sys; print(json.dumps(dict(zip(["name", "word", "person", "place", "room", "handover", "folder", "owner"], sys.argv[1:]))))' \
  "$c" "$w" "$LEAD" "$COMPANY" "$ROOM" "$HANDOVER" "$F" "$OWNER" > "$T/company.json"
echo "move $c: green in ${secs} s (room ${ROOM:0:12}, lead ${LEAD:0:12})"
# One side of the paired clock: the company, its door, A's data folder and A's process, then this vault stands until it
# is told to stop.
cp "$T/company.json" "$STAND/company.json" && echo "$DOOR_A" > "$STAND/door" && echo "$T/a.data" > "$STAND/data" \
  && echo "$A_PID" > "$STAND/pid" && touch "$STAND/ready"
for i in $(seq 1 7200); do [ -f "$STAND/stop" ] && exit 0; sleep 1; done
exit 0
