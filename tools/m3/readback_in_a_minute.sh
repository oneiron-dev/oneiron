#!/usr/bin/env bash
# readback_in_a_minute.sh: AN UPGRADE'S READBACK ENDS WITHIN A MINUTE, AND READS THE SAME (row
# m3-readback-and-census-in-a-minute). At 05:52 on 8 Dec the lane tool's four readbacks of an upgrade (what A and B hold,
# before and after) took 38m49s and the two censuses 21m51s, while a row lands every 15 minutes. Where the time went,
# measured on the lane's vault: every read was one `oneiron call`, one request at the door, and a request waits for a
# turn of the host's loop (3.5 to 6.5 s for `status` alone); a proved call on B is two (its challenge and the call), each
# over its own ssh. The mend (tools/m2/trial.sh holds, tools/m2/door_reads.py) asks the same reads through the door's
# `calls`: every place's notes in one request, every room's next page in one request a round, on B by one ssh.
#   [M1_HOST_B=<ssh name>] [M3_CENSUS=<vault_census.py>] bash tools/m3/readback_in_a_minute.sh [--keep]
# Its OWN vault (tools/m2/trial.sh start with M2_VAULT=readback-in-a-minute, on A and B; never the lane's or the trial
# vault), with notes, talk and tasks installed, filled by tools/m3/fill_history.py: 300 rows at the table's place, a
# place and a room for each seat, plans, results and the seats' turns; then THE LANE'S ACTS on that table (row
# m3-readback-check-fills-the-whole-table), by tools/m3/fill_lane_acts.py: three builders attached as the lane attaches
# one (lane_builder of tools/m2/lane.sh), each with its own key at the seats' side, take 200 rows (tasks.take), hand in
# 150 (program.hand_in), 120 land (program.restore_landing as the Owner, the landed record lane.sh import keeps, then
# tasks.finish "landed at <commit> from <branch>" by the holder, as the landing closes a row), 30 are reopened
# (tasks.give_back "reopened on the lane's table: ...") and 40 questions are asked (tasks.ask), 30 answered by the Owner
# (tasks.answer); one line counts each kind. Then the readback of trial.sh (holds, as
# `lane.sh upgrade` runs it) on A and on B, the unmended path (M2_READBACK=one) and the mended one, each timed; then the
# census by the command the upgrade ships to A (`python3 -I - <vault> 120 < <census>`): the unmended one (M3_CENSUS, the
# lane's vault_census.py, else tools/m2/door_census.py with M2_CENSUS=one, one `oneiron call` a read as that one asks) and
# the mended tools/m2/door_census.py, each timed. Green when each mended readback and the mended census end within 60 s
# AND give the same bytes as the unmended path on the same vault (the census's JSON but its moment "at").
# Then its vault is taken down on both machines; --keep leaves it standing.
# The times print as "time <what>: <s> s"; the last line: "readback_in_a_minute: green (...)" or "... red (<why>)".
# M3 piece: 6
# Exit 0 green, 1 red, 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
M2=$ROOT/tools/m2
# shellcheck source=../m1/lib.sh
. "$ROOT/tools/m1/lib.sh"
# shellcheck source=../m2/lane.sh
. "$M2/lane.sh"
KEEP=no
case "$#:${1:-}" in 0:) ;; 1:--keep) KEEP=yes ;; *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;; esac
exec < /dev/null
m1_config
export M2_VAULT=readback-in-a-minute M2_VAULT_SAYS="The vault of the check readback_in_a_minute"
export M1_COMMIT=${M1_COMMIT:-$(git -C "$ROOT" rev-parse --short=10 HEAD 2>/dev/null || echo readback-in-a-minute)}
ROWS=${M3_ROWS:-300}
SEATS="s1 s2 s3"
UNIT=oneiron-$M2_VAULT
REL=.local/share/oneiron/$M2_VAULT
DA=$HOME/$REL
DB=""
T=$(mktemp -d /tmp/readback-in-a-minute.XXXXXX)
WHY=""; ACTS=""
oa() { ( cd "$T" && ONEIRON_DOOR=$DA/keys/door timeout "${M1_CALL_SECS:-60}" "$DA/bin/oneiron" "$@" ); }
ob() { local q; q=$(printf '%q ' "$@"); on_b "cd $DB && ONEIRON_DOOR=$DB/keys/door timeout ${M1_CALL_SECS:-60} $DB/bin/oneiron $q"; }
on_side() { if [ "$1" = a ]; then bash -c "$2"; else "${M1_SSH[@]}" "$M1_HOST_B" "$2"; fi; }
down() {
  local side
  for side in a b; do
    [ "$side" = a ] || [ -n "$M1_HOST_B" ] || continue
    on_side "$side" "for u in $UNIT-path $UNIT; do systemctl --user disable --now \$u; systemctl --user stop \$u; systemctl --user reset-failed \$u; done >/dev/null 2>&1; rm -f \$HOME/.config/systemd/user/$UNIT.service \$HOME/.config/systemd/user/$UNIT-path.service; systemctl --user daemon-reload; rm -rf \$HOME/$REL \$HOME/$REL.seats \$HOME/$REL.lock" > /dev/null 2>&1
  done
}
cleanup() { [ "$KEEP" = yes ] || down; rm -rf "$T"; }
trap cleanup EXIT
# trial.sh's own readback, as `lane.sh upgrade` runs it: its functions taken from the file, run with its names
M2_LIST='{"kind":null,"tag":null,"about":null,"count":null}'
call_on() { local side=$1; shift; if [ "$side" = a ]; then oa call "$@"; else ob --as "$DB/ann" call "$@"; fi; }
eval "$(sed -n '/^holds() {$/,/^}$/p; /^holds_calls() {$/,/^}$/p' "$M2/trial.sh")"
declare -F holds > /dev/null && declare -F holds_calls > /dev/null || { echo "readback_in_a_minute: red (trial.sh has no holds and holds_calls)"; exit 1; }
ms() { date +%s%3N; }
secs() { python3 -I -c 'import sys; print("%.1f" % (int(sys.argv[1]) / 1000))' "$1"; }
# readback <side> <one|calls> <out>: trial.sh's readback of that side by that path, timed (TOOK, in ms)
readback() {
  local t0 rc; t0=$(ms)
  if [ "$2" = one ]; then ( HERE=$M2; M2_READBACK=one holds "$1" "$3" ) > "$T/rb.$1.$2.err" 2>&1
  else ( HERE=$M2; holds_calls "$1" "$3" ) > "$T/rb.$1.$2.err" 2>&1; fi; rc=$?
  TOOK=$(( $(ms) - t0 )); echo "time readback ${1^^} $([ "$2" = one ] && echo "one call a read (unmended)" || echo "calls (mended)"): $(secs "$TOOK") s ($(wc -l < "$3" 2> /dev/null || echo 0) lines)"
  [ "$rc" = 0 ] || WHY="the readback of ${1^^} by '$2' failed: $(first "$T/rb.$1.$2.err")"
  return "$rc"
}

check() {
  [ -n "$M1_HOST_B" ] || { WHY="no second machine: M1_HOST_B is not set (nor in $M1_CONF_FILE); the starter needs it"; return 1; }
  local home; home=$("${M1_SSH[@]}" "$M1_HOST_B" 'echo $HOME' 2> "$T/ssh.err") && [ -n "$home" ] || { WHY="ssh to $M1_HOST_B failed: $(first "$T/ssh.err")"; return 1; }
  DB=$home/$REL; TB=$DB
  down
  local t0; t0=$(ms)
  bash "$M2/trial.sh" start > "$T/start.out" 2>&1
  grep -q '^trial vault green: made now' "$T/start.out" || { WHY="the starter did not make the vault: $(grep -m1 '^trial vault' "$T/start.out" | cut -c1-300)"; return 1; }
  echo "time the vault made on A and B: $(secs $(( $(ms) - t0 ))) s"
  local p
  for p in notes talk tasks; do
    ask "\`install $p\` at A's door" "$T/install.$p" oa install "$p" || return 1
    sleep "${M1_TURN_SECS:-2}"
  done
  local table i; table=$(oa id 2> "$T/id.err" | head -1); [ -n "$table" ] || { WHY="\`id\` on A drew no place: $(first "$T/id.err")"; return 1; }
  { echo "$table"; for i in $(seq 1 40); do oa id; done; } > "$DA/places"; : > "$DA/rooms"
  t0=$(ms); local f0=$t0 s
  python3 -I "$HERE/fill_history.py" "$DA/keys/door" "$table" "$DA/places" "$DA/rooms" "$ROWS" "$T/tasks" > "$T/fill" 2>&1 || { WHY="the fill failed: $(first "$T/fill")"; return 1; }
  echo "filled in $(secs $(( $(ms) - t0 ))) s: $(cat "$T/fill")"
  # THE LANE'S ACTS: the builders attached at the table's place (the record `table` beside the vault names it), then
  # their claims, hand-ins, landings, reopens and questions, and the Owner's answers
  printf '%s\n' "$table" > "$DA/table"
  t0=$(ms)
  trial_vault || return 1
  for s in $SEATS; do lane_builder "$s" > "$T/attach.$s" 2>&1 || { WHY="the builder $s was not attached as the lane attaches one: $WHY"; return 1; }; done
  echo "time $(wc -w <<< "$SEATS") builders attached: $(secs $(( $(ms) - t0 ))) s"
  t0=$(ms)
  python3 -I "$HERE/fill_lane_acts.py" "$DA/keys/door" "$SEAT_A" "$PA" "$table" "$T/tasks" "$T/repo" $(for s in $SEATS; do echo "$DA/lead-$s"; done) > "$T/acts" 2>&1 \
    || { WHY="the lane's acts failed: $(first "$T/acts")"; return 1; }
  ACTS=$(tail -1 "$T/acts")
  echo "the lane's acts in $(secs $(( $(ms) - t0 ))) s: $ACTS"
  echo "time the whole fill: $(secs $(( $(ms) - f0 ))) s"
  # B holds what A holds once its copy has come: the mended readbacks of both agree (at most 3 minutes)
  for i in $(seq 1 36); do
    ( HERE=$M2; holds_calls a "$T/sa" && holds_calls b "$T/sb" ) > /dev/null 2>&1 && cmp -s "$T/sa" "$T/sb" && break
    [ "$i" -lt 36 ] || { WHY="B does not hold what A holds 3 minutes after the fill ($(wc -l < "$T/sa") lines on A, $(wc -l < "$T/sb" 2>/dev/null) on B)"; return 1; }
    sleep 5
  done
  local side path worst=0 took=""
  for side in a b; do
    readback "$side" one "$T/$side.one" || return 1; took="$took ${side^^} unmended $(secs "$TOOK") s"
    readback "$side" calls "$T/$side.calls" || return 1; took="$took, mended $(secs "$TOOK") s;"
    [ "$TOOK" -gt "$worst" ] && worst=$TOOK
    cmp -s "$T/$side.one" "$T/$side.calls" || { WHY="the mended readback of ${side^^} differs from the unmended one: $(diff "$T/$side.one" "$T/$side.calls" | head -3 | tr '\n' ' ' | cut -c1-300)"; return 1; }
    [ "$TOOK" -le 60000 ] || { WHY="the mended readback of ${side^^} took $(secs "$TOOK") s, over 60 s"; return 1; }
  done
  local lines; lines=$(wc -l < "$T/a.calls")
  # THE CENSUS by the command the upgrade ships to A: the unmended (M3_CENSUS, the lane's vault_census.py, else
  # door_census.py's own one-call-a-read path) and the mended one (tools/m2/door_census.py), each timed; equal but for "at"
  local unmended=$M2/door_census.py says="door_census.py with M2_CENSUS=one" c k ctook=""
  if [ -n "${M3_CENSUS:-}" ]; then [ -f "$M3_CENSUS" ] || { WHY="M3_CENSUS=$M3_CENSUS is no file"; return 1; }; unmended=$M3_CENSUS; says="M3_CENSUS"; fi
  for k in one calls; do
    t0=$(ms)
    if [ "$k" = one ]; then M2_CENSUS=one python3 -I - "$M2_VAULT" 120 < "$unmended" > "$T/census.$k.json" 2> "$T/census.$k.err"
    else python3 -I - "$M2_VAULT" 120 < "$M2/door_census.py" > "$T/census.$k.json" 2> "$T/census.$k.err"; fi
    TOOK=$(( $(ms) - t0 )); echo "time census $([ "$k" = one ] && echo "one call a read (unmended, $says)" || echo "calls (mended)"): $(secs "$TOOK") s"
    python3 -I -c 'import json, sys; d = json.load(open(sys.argv[1])); d.pop("at"); open(sys.argv[2], "w").write(json.dumps(d)); sys.exit(1 if d["errors"] else 0)' "$T/census.$k.json" "$T/census.$k.cmp" 2> /dev/null \
      || { WHY="the census by '$k' did not read everything: $(first "$T/census.$k.err" "$T/census.$k.json")"; return 1; }
    if [ "$k" = one ]; then ctook=" unmended $(secs "$TOOK") s"; else ctook="$ctook, mended $(secs "$TOOK") s"; fi
  done
  cmp -s "$T/census.one.cmp" "$T/census.calls.cmp" || { WHY="the mended census differs from the unmended one: $(cmp "$T/census.one.cmp" "$T/census.calls.cmp" | head -1)"; return 1; }
  [ "$TOOK" -le 60000 ] || { WHY="the mended census took $(secs "$TOOK") s, over 60 s"; return 1; }
  c=$(python3 -I -c 'import json, sys; d = json.load(open(sys.argv[1])); n = lambda k: sum(len(v) for v in d[k].values()); print("%d places, %d rooms, %d notes, %d turns, %d tasks" % (len(d["places"]), len(d["rooms"]), n("notes"), n("turns"), n("tasks")))' "$T/census.calls.json")
  local census="the census in time and unchanged:$ctook, the same JSON ($c)"
  WHY="the readback and the census are in time and unchanged, on a table of $ROWS rows with $ACTS: the readback$took the same $lines lines on each path; $census"
}

if check; then echo "readback_in_a_minute: green ($WHY)"; exit 0; else echo "readback_in_a_minute: red (${WHY:-no answer})"; exit 1; fi
