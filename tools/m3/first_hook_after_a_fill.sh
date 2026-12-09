#!/usr/bin/env bash
# first_hook_after_a_fill.sh: THE FIRST HOOK START AFTER A LARGE FILL ANSWERS IN TIME (row m3-first-hook-after-a-fill-in-time;
# the owner's line 1: move the rest in). Its OWN throwaway vault on A (this machine) and B (a second host on this machine;
# no ssh), made and removed, with the fill of tools/m3/ten_companies.sh at its full size: no unit, no lane or trial folder,
# no lead started, no model, no key printed. A runs with ONEIRON_TURN_TRACE (its loop's own clock in its run log).
#   move     ten fixture companies move in by the one command, each plays its three scripted turns (as ten_companies.sh)
#   fill     500 turns a company (M3_FILL), ten at once, by talk_turn_post through each kit's MCP server
#   first    right after the fill's last write, with no pause: the first hook start of c01 through a counting door in
#            front of the kit's own (each line the hook sends: its seconds as the hook waits and the rows A's store read
#            for it, by the door's rows_read before and after), then the next ten hook starts; printed with the seconds
#            since the last write, the host's 1-minute load, the host's longest turn and the longest wait of a line at
#            its door in the hook's window (from the trace), and the paying call (the inner call that took most)
#   bursts   THE CASE WHERE THE COST WAS SEEN (A's peer B behind: A's loop handing it the backlog of the fill's writes),
#            brought about three times: B is stopped before the burst (A's hand-overs to it are refused meanwhile), 100
#            more turns a company (M3_BURST) are written ten at once, B is started again after the burst's last write,
#            the check waits until A's trace says A handed B the backlog (host.sent, after A's pause for a refused path)
#            and then at once the first hook start as above, while B is behind (so the bound is tried three times there)
#   restarts three times: A's process stopped and started again over the filled store (B runs on); from the moment its
#            door answers status (ready), the first hook start as above; the seconds from start to ready are printed, one
#            LACKS line a restart over 30 s
#   judge    every first hook start measured returns in at most 5 s (pre-registered by the row; not moved), and the case B
#            behind was brought about three times (else red: the check did not measure it)
# With no M1_PROGRAM it builds this tree's program first (cargo).
#   [M1_PROGRAM=<oneiron>] [M3_FILL=<turns a company>] [M3_BURST=<turns>] bash tools/m3/first_hook_after_a_fill.sh [--keep]
# One line a case, then the last line: "first hook after a fill: green: every first hook start within 5 s (...); the
# paying call <verb>; <n> LACKS lines" or "first hook after a fill: red, <first unexpected answer>"; exit 0, 1, 2 (usage).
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
red() { echo "first hook after a fill: red, $1"; exit 1; }
export ONEIRON_TURN_TRACE=1
build || red "$WHY"
need_a && need_pack notes && need_pack talk && need_b || red "$WHY"
PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
WORDS=(alder birch cedar damson elder fennel ginkgo hazel juniper larch)
FILL=${M3_FILL:-500}; BURST=${M3_BURST:-100}
export M3_T=$T M3_PA=$PA M3_DOOR_A=$DOOR_A M3_M2=$m2 M3_FILL=$FILL M3_LOG_A=$T/a.run.log
for i in $(seq 1 10); do
  c=$(printf 'c%02d' "$i"); w=${WORDS[$((i - 1))]}; F=$T/folder-$c
  mkdir -p "$F" || red "no folder for $c"
  printf '# Handover of %s\nNEXT: fold the %s ledger, page %d, and measure the margin notes.\nOpen: the %s column of page %d.\n' "$c" "$w" "$i" "$w" "$((i + 2))" > "$F/HANDOVER.md"
  move_company_in "$c" "$F" > "$T/move.$c" 2>&1 || red "$c did not move in: $WHY $(first "$T/move.$c")"
  python3 -I -c 'import json, sys; print(json.dumps(dict(zip(["name", "word", "person", "place", "room", "handover", "folder"], sys.argv[1:]))))' \
    "$c" "$w" "$LEAD" "$COMPANY" "$ROOM" "$HANDOVER" "$F" >> "$T/companies.jsonl"
  python3 -I "$here/ten_companies.py" turns "$c" > "$T/turns.$c" 2> "$T/turns.$c.err" || red "$c's turns: $(tail -n 1 "$T/turns.$c" | sed 's/^red: //') $(first "$T/turns.$c.err")"
done
echo "move: green (ten companies moved in by the one command, three turns each through its kit)"
py() { python3 -I "$here/first_hook_after_a_fill.py" "$@" 2> "$T/py.err" || { [ -s "$T/py.err" ] && echo "(its standard error: $(first "$T/py.err"))" >&2; exit 1; }; }
py fill
py first "after the fill"
for k in 1 2 3; do
  stop_b
  py burst "$BURST"
  tb=$(date +%s.%N)
  start_b --peer "$A_MACHINE=$(peer_door_of_a)" || red "B did not start again after burst $k: $WHY"
  py handed "$tb" "burst $k"
  py first "after burst $k, B behind"
done
READY=()
for r in 1 2 3; do
  stop_a
  t0=$(date +%s.%N)
  start_a "${A_FLAGS[@]}" || red "A did not start again (restart $r): $WHY"
  READY+=("$(python3 -I -c "import sys; print('%.2f' % (float(sys.argv[2]) - float(sys.argv[1])))" "$t0" "$(date +%s.%N)")")
  echo "restart $r: A stopped and started over the filled store, ready (its door answers status) in ${READY[-1]} s"
  py first "after restart $r"
done
py judge "${READY[@]}"
