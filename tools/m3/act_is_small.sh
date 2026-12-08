#!/usr/bin/env bash
# act_is_small.sh: AN ACT IS SMALL IN THE VAULT, a few kilobytes of disk and of memory, not a hundred (row
# m3-an-act-is-small-in-the-vault; the owner's line 1: ten companies and the builders write all day into one vault that
# is held in memory; q165 and q168 measured 77 KB of data and 277 KB of RSS an act in the year-old mix at 4000 to 6000
# acts, a note 21 to 28 KB of journal). Its OWN throwaway vault on this machine, stood by the write-flat check
# (tools/m3/write_flat_in_old_vault.sh --stand: one fixture company moved in, its kit in its folder), made and removed:
# no unit, no lane or trial folder, no lead started, no model, no key printed. No clock.
#   fill    4000 acts (M3_ACTS) in the year-old mix by the write-flat check's own fill (imported from
#           tools/m3/write_flat_in_old_vault.py, not copied): of each 20 acts 7 turns of the room, 1 post (the lead's ask
#           through its kit's MCP server), 8 notes and 4 held notes; one line a 2000 acts;
#   rest    the vault comes to rest (its commit held still 5 s);
#   kinds   the journal bytes by record kind of ONE note, ONE held note, ONE turn and ONE post, each alone and at rest: the
#           door's `status` names what this process appended to its journal by kind (`journal_by_kind`: a put by its
#           row's kind, a delete by its table, the store's own steps by name), read before and after the act;
#   size    the data bytes an act (the vault's data folder over the acts; its image and journal beside) and the RSS an
#           act of the vault's process at rest, printed beside the head's 77 KB and 277 KB (q165, q168 at eff6739ec).
# BOUND, set before the mend: at most 20 KB of data an act and 70 KB of RSS an act. Else one line a bound passed:
# "LARGE: <what>: <n> KB an act (bound <b> KB; the head's <h> KB)".
# With no M1_PROGRAM it builds this tree's program first (cargo).
#   [M1_PROGRAM=<oneiron>] [M3_ACTS=4000] bash tools/m3/act_is_small.sh [--keep]
# One line a 2000 acts, one a kind of act, the size lines, then the last line: "act is small: green: an act is small in
# the vault ..." or "act is small: red, <why>"; exit 0, 1, 2 (usage).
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
red() { echo "act is small: red, $1"; exit 1; }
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
M3_ONE=$S M3_M2=$m2 M3_HERE=$here M3_ACTS=${M3_ACTS:-4000} python3 -I "$here/act_is_small.py" 2> "$T/act.err"; rc=$?
stop_one
if [ "$rc" != 0 ] && [ -s "$T/act.err" ]; then echo "(its standard error: $(tail -n 3 "$T/act.err" | tr '\n' ' ' | cut -c1-400))" >&2; fi
exit "$rc"
