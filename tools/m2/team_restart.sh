#!/usr/bin/env bash
# team_restart.sh: EIGHT SEATS' OPEN TURNS SURVIVE A HOST RESTART (batch read of the team: eight builders, a host that
# restarts under their open turns).   [M1_PROGRAM=<oneiron>] [TEAM_CRASH=1] bash tools/m2/team_restart.sh [--keep]
# TEAM_CRASH=1 replaces the graceful `stop` with SIGKILL of THIS check's own scratch host child (no unit, no service):
# the abrupt restart under the eight open turns. With no TEAM_CRASH the check is exactly as before.
# With no M1_PROGRAM, the program of this tree is built as tools/m2/idle.sh builds it. Its OWN vault on this machine
# (tools/m1/lib.sh), the seats' side of the door open (tools/m2/seat.sh); no trial vault, no model and no B are touched.
# The Owner makes eight agent seats, each with a key of its own, a place of its own, the role member at that place and
# a room there, and adds each to its room. Then, with its key folder and the seats' door alone, each seat starts a turn
# (hook start --query), all eight at one moment. The Owner reads each room: one turn of that seat, Incomplete.
# Then the host is stopped and started again on the same folders, and all eight seats end their turns together
# (hook end, asked / done and said). The Owner reads each room again: the same one turn per seat, Complete on its end
# and its row, its ask once and its said once, and no other seat's said.
# One line: "team restart: green (...)" or "team restart: red (<the first answer not expected>)"; lines "passed: ..."
# come before it. --keep leaves the vault's folder. Exit 0 green, 1 red, 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
# shellcheck source=../m1/lib.sh
. "$ROOT/tools/m1/lib.sh"
# shellcheck source=seat.sh
. "$HERE/seat.sh"
SEATS=${M2_TEAM_SEATS:-8}
while [ $# -gt 0 ]; do
  case "$1" in
    --keep) M1_KEEP=1; shift ;;
    *) sed -n '2,18p' "$0"; exit 2 ;;
  esac
done
exec < /dev/null
m1_config
M1_HOST_B=""
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
T=$(mktemp -d /tmp/m2-team-restart.XXXXXX)
trap m1_cleanup EXIT

M2_INVITE='{"kind":"Agent","label":"builder-@N@","lasts":86400000,"by_link":false,"asks_account":false}'
M2_ACCEPT='{"invitation":"@INVITATION@"}'
M2_ROLE='{"holder":{"kind":"Person","id":"@PERSON@"},"role":"member","reach":{"At":@PLACE@}}'
M2_NAME_AGENT='{"agent":"@PERSON@","machine":"@MACHINE@","moved_from":null}'
M2_ADD='{"room":"@ROOM@","who":"@PERSON@","history":"Full","role":null}'
M2_OPENED="turn started with the vault's recall"

build() {
  [ -z "$M1_PROGRAM" ] || return 0
  local pkg="" bin=""
  read -r pkg bin < <(python3 -I -c 'import sys, tomllib; t = tomllib.load(open(sys.argv[1], "rb")); p = t["package"]["name"]; b = [x.get("name", p) for x in t.get("bin", [])]; print(p, b[0] if b else p)' "$ROOT/hosts/home/Cargo.toml" 2>/dev/null)
  [ -n "$pkg" ] || { WHY="no M1_PROGRAM, and this tree has no program of hosts/home to build"; return 1; }
  ( cd "$ROOT" && PATH=$HOME/.cargo/bin:$PATH && cargo build -q -p host-node && cargo build -q -p "$pkg" ) > "$T/build.log" 2>&1 \
    || { WHY="the program of this tree does not build: $(grep -m1 -E '^error' "$T/build.log" | cut -c1-200)"; return 1; }
  M1_PROGRAM=$ROOT/target/debug/$bin
  [ -x "$M1_PROGRAM" ] || { WHY="the build left no program target/debug/$bin"; return 1; }
}

# make_seat <n>: the Owner's acts at A's door for seat n; its person, key folder, room, place and words go to seats.jsonl
make_seat() {
  local n=$1 inv enrol call person key room sp
  ask "people.invite of builder $n" "$T/inv$n" oa call people.invite "$(fill "$M2_INVITE" N "$n")" || return 1
  inv=$(jget "$T/inv$n" invitation) || { WHY="people.invite of seat $n answered no invitation: $(first "$T/inv$n")"; return 1; }
  person=$(jget "$T/inv$n" person) || { WHY="people.invite of seat $n answered no person: $(first "$T/inv$n")"; return 1; }
  ask "people.accept of seat $n" "$T/acc$n" oa call people.accept "$(fill "$M2_ACCEPT" INVITATION "$inv")" || return 1
  ask "\`id\` on A for seat $n's own place" "$T/place$n" oa id || return 1
  sp=$(head -1 "$T/place$n"); [ -n "$sp" ] || { WHY="\`id\` drew no place for seat $n"; return 1; }
  ask "grant.give_role of member at seat $n's place" "$T/role$n" oa call grant.give_role "$(fill "$M2_ROLE" PERSON "$person" PLACE "$sp")" || return 1
  [ "$(jget "$T/role$n" answer)" = done ] || { WHY="grant.give_role at seat $n's place did not answer done: $(first "$T/role$n")"; return 1; }
  ask "machine.name_agent of seat $n" "$T/named$n" oa call machine.name_agent "$(fill "$M2_NAME_AGENT" PERSON "$person" MACHINE "$A_MACHINE")" || return 1
  [ "$(jget "$T/named$n" answer)" = done ] || { WHY="machine.name_agent of seat $n did not answer done: $(first "$T/named$n")"; return 1; }
  key=$T/seat$n
  ask "\`key new <folder> --person <seat $n>\`" "$T/key$n" oa key new "$key" --person "$person" || return 1
  enrol=$(jget "$T/key$n" args_raw) || { WHY="\`key new --person\` of seat $n printed no args_raw (the output is not shown: it holds the key)"; return 1; }
  call="m2-team-restart-enrol-$n-$(basename "$T")"
  oa call people.enrol_key --call "$call" --args-raw "$enrol" > "$T/a.enrol$n" 2> "$T/a.enrol$n.err" \
    || { WHY="people.enrol_key of seat $n's key was refused: $(first "$T/a.enrol$n.err" "$T/a.enrol$n")"; return 1; }
  case "$(jget "$T/a.enrol$n" answer)" in
    done) ;;
    held) cp "$T/a.enrol$n" "$T/a.enrol"; owners_confirm "$call" "$enrol" || return 1 ;;
    *) WHY="people.enrol_key of seat $n's key answered neither done nor held: $(first "$T/a.enrol$n")"; return 1 ;;
  esac
  ask "scope.make_room for seat $n" "$T/rm$n" oa call scope.make_room --place "$sp" "$M1_MAKE_ROOM" || return 1
  room=$(room_made "$T/rm$n") || { WHY="scope.make_room for seat $n answered no room: $(first "$T/rm$n")"; return 1; }
  ask "scope.add_to_room of seat $n" "$T/add$n" oa call scope.add_to_room --place "$sp" "$(fill "$M2_ADD" ROOM "$room" PERSON "$person")" || return 1
  [ "$(jget "$T/add$n" answer)" = done ] || { WHY="scope.add_to_room of seat $n did not answer done: $(first "$T/add$n")"; return 1; }
  python3 -I -c 'import json, sys; print(json.dumps({"person": sys.argv[1], "key": sys.argv[2], "room": sys.argv[3], "place": sys.argv[4], "ask": sys.argv[5], "said": sys.argv[6]}))' \
    "$person" "$key" "$room" "$sp" "read sample number $n and keep every line with its confidence" "sample $n read: the total and each line kept" >> "$T/seats.jsonl"
  passed "seat $n: ${person:0:12}, a key of its own, its own place, the role member there and a room"
}

# plan <phase> <out>: the client's plan, the seats in seats.jsonl; an end names the turn its start opened (opened<N>)
plan() {
  python3 -I - "$T" "$M1_PROGRAM" "$T/a.seat" "$1" "$2" "$SEATS" <<'PY'
import json, sys
t, program, door, phase, out, seats = sys.argv[1:7]
rows = [json.loads(line) for line in open(f"{t}/seats.jsonl") if line.strip()]
for n, seat in enumerate(rows, 1):
    if phase == "end":
        seat["turn"] = open(f"{t}/opened{n}").read().strip()
json.dump({"program": program, "door": door, "tmp": t, "phase": phase, "secs": 120, "seats": rows}, open(out, "w"))
PY
}

# read_rooms: the Owner reads each seat's room at the seat's own place
read_rooms() {
  local n sp
  for n in $(seq 1 "$SEATS"); do
    sp=$(sed -n "${n}p" "$T/seats.jsonl" | python3 -I -c 'import json,sys; print(json.load(sys.stdin)["place"])')
    oa call talk.read.room --place "$sp" "{\"room\":\"$(sed -n "${n}p" "$T/seats.jsonl" | python3 -I -c 'import json,sys; print(json.load(sys.stdin)["room"])')\",\"after\":null,\"rows\":null}" > "$T/room$n" 2> "$T/room$n.err" \
      || { WHY="the Owner's talk.read.room of seat $n's room was refused: $(first "$T/room$n.err" "$T/room$n")"; return 1; }
  done
}

# check <phase>: the checker over the owner's reads
check() {
  local out
  out=$(python3 -I "$HERE/team_restart_check.py" "$T/seats.jsonl" "$1" "$T") || { WHY="the rooms after $1: $(python3 -I "$HERE/team_restart_check.py" "$T/seats.jsonl" "$1" "$T" | head -c 1200)"; return 1; }
  python3 -I -c 'import json,sys; d=json.loads(sys.argv[1]); print("%d seats, %d turns" % (d["seats"], d["turns"]))' "$out"
}

team_restart() {
  build || return 1
  need_a && need_pack notes && need_pack talk || return 1
  local n
  : > "$T/seats.jsonl"
  for n in $(seq 1 "$SEATS"); do make_seat "$n" || return 1; done
  plan start "$T/plan-start.json" || { WHY="the start plan was not written"; return 1; }
  python3 -I "$HERE/team_restart_client.py" "$T/plan-start.json" > "$T/start.json" 2> "$T/start.err"
  [ "$(jget "$T/start.json" ok)" = true ] || { WHY="the eight starts: $(jget "$T/start.json" why)$(first "$T/start.err")"; return 1; }
  read_rooms || return 1
  check start > "$T/start.check" || return 1
  passed "the $SEATS seats started their turns together ($(cat "$T/start.check")): one Incomplete turn of each seat in its own room"
  if [ "${TEAM_CRASH:-0}" = 1 ]; then
    # TEAM_CRASH=1: SIGKILL only THIS check's own scratch host child (no unit, no service): the abrupt restart.
    kill -9 "$A_PID" 2>/dev/null; wait "$A_PID" 2>/dev/null; A_PID=""
    passed "the host was SIGKILLed (TEAM_CRASH=1), not stopped gracefully"
  else
    stop_a
    [ -z "$A_PID" ] || { WHY="the host did not stop"; return 1; }
  fi
  start_a || return 1
  ask "status on the restarted host" "$T/status" oa status || return 1
  [ -n "$(jget "$T/status" commit)" ] || { WHY="the restarted host answers no status: $(first "$T/status")"; return 1; }
  passed "the host stopped and started again on the same folders (commit $(jget "$T/status" commit))"
  plan end "$T/plan-end.json" || { WHY="the end plan was not written"; return 1; }
  python3 -I "$HERE/team_restart_client.py" "$T/plan-end.json" > "$T/end.json" 2> "$T/end.err"
  [ "$(jget "$T/end.json" ok)" = true ] || { WHY="the eight ends after the restart: $(jget "$T/end.json" why)$(first "$T/end.err")"; return 1; }
  python3 -I - "$T" "$SEATS" <<'PY' || { WHY="the client's end lines do not name each seat's turn"; return 1; }
import json, sys
t, n = sys.argv[1], int(sys.argv[2])
rows = json.load(open(f"{t}/end.json"))["seats"]
assert len(rows) == n, rows
for i, row in enumerate(rows, 1):
    json.dump(row, open(f"{t}/end{i}.json", "w"))
PY
  read_rooms || return 1
  check end > "$T/end.check" || return 1
  passed "the $SEATS ends after the restart each went on with the turn its own start opened ($(cat "$T/end.check")): Complete on each end and row, ask and said once each, no other seat's words"
  WHY="$SEATS seats, one open turn each; the host stopped and started again; each end completed the turn its own start opened after the restart"
}

WHY=""
if team_restart; then echo "team restart: green ($WHY)"; exit 0; else echo "team restart: red (${WHY:-no answer})"; exit 1; fi
