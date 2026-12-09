#!/usr/bin/env bash
# act_memory_at_rest.sh: AN ACT IS SMALL IN MEMORY, at most 70 KB of the vault's memory an act at rest, the heap named by
# holder (row m3-an-act-is-small-in-memory; the owner's line 1: ten companies and the builders write all day into one
# vault held in memory; q173 read 128.8 KB of RSS an act at rest at 4002 acts of the year-old mix at the head, 503 MB,
# peak 638 MB). Its OWN throwaway vault on this machine, stood by the write-flat check (tools/m3/write_flat_in_old_vault.sh
# --stand), made and removed: no unit, no lane or trial folder, no lead started, no model, no key printed. No clock.
#   probe   before the fill: one note, one held note (its holder the Owner), two turns; each read back, with a page of the
#           room, as they read now;
#   fill    to 2000 and to 4000 acts (M3_ACTS) by the fill act_is_small.sh fills with (the write-flat check's own fill,
#           imported from tools/m3/write_flat_in_old_vault.py with act_is_small.py's mix: of each 20 acts 7 turns, 1 post,
#           8 notes, 4 held notes), the vault brought to rest each time (its commit held still 5 s);
#   holders at each rest, the bytes held by holder as the door's `status` names them (`held_by_holder`: the rows of each
#           table, the commit of each row, the kept feed, the markers, the cursors, the blobs' uses, each with the spare
#           capacity of its chunks; and `heap`: what the program's allocator holds live), the largest first, and the RSS;
#   size    the RSS an act at rest at 4000 beside the head's 128.8 KB, the growth an act from 2000 to 4000, the peak;
#   reads   the note, the held note, the turn and the room page read again at rest: the same as before the fill.
# BOUND, set before the mend: at most 70 KB of RSS an act at rest at 4000 acts AND at most 70 KB an act of growth from
# 2000 to 4000. Else one line a bound passed: "LARGE: <what>: <n> KB an act (bound 70 KB; the head's 128.8 KB)".
# With no M1_PROGRAM it builds this tree's program first (cargo).
#   [M1_PROGRAM=<oneiron>] [M3_ACTS=4000] bash tools/m3/act_memory_at_rest.sh [--keep]
# The probe line, one table a rest, the size lines, the reads line, then the last line: "act memory at rest: green: an
# act is small in memory ..." or "act memory at rest: red, <why>"; exit 0, 1, 2 (usage).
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
red() { echo "act memory at rest: red, $1"; exit 1; }
build || red "$WHY"
S=$T/one; mkdir -p "$S"
M1_PROGRAM=$M1_PROGRAM bash "$here/write_flat_in_old_vault.sh" --stand "$S" > "$T/one.log" 2>&1 &
pid=$!
stop_one() { touch "$S/stop"; wait "$pid" 2> /dev/null; }
for i in $(seq 1 600); do
  [ -f "$S/ready" ] && break
  kill -0 "$pid" 2> /dev/null || red "the vault did not stand: $(tail -n 2 "$T/one.log" | tr '\n' ' ' | cut -c1-300)"
  sleep 1
done
[ -f "$S/ready" ] || { stop_one; red "the vault did not stand in 600 s"; }
grep -h '^move ' "$T/one.log"
M3_ONE=$S M3_M2=$m2 M3_HERE=$here M3_ACTS=${M3_ACTS:-4000} python3 -I "$here/act_memory_at_rest.py" 2> "$T/act.err"; rc=$?
stop_one
if [ "$rc" != 0 ] && [ -s "$T/act.err" ]; then echo "(its standard error: $(tail -n 3 "$T/act.err" | tr '\n' ' ' | cut -c1-400))" >&2; fi
exit "$rc"
