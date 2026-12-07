#!/usr/bin/env bash
# hook_start_race.sh: SESSIONS UNDER ONE KEY START AT THE SAME MOMENT IN ONE ROOM (q53, the builders' move: a builder
# and its helper under one key start together at every row).
#   [M1_PROGRAM=<oneiron>] bash tools/m2/hook_start_race.sh [--keep]
# With no M1_PROGRAM, the program of this tree is built as tools/m2/idle.sh builds it. Its OWN vault on this machine
# (tools/m1/lib.sh), its host started with the seats' side of the door (tools/m2/seat.sh); no model is called and no
# trial vault touched. The Owner makes a person with ONE key of its own (an agent, the role member, its machine named,
# its key enrolled). Then 5 rounds, each in a fresh EMPTY room at a place of its own (q43, q44): 4 sessions under that
# key, released by one barrier (tools/m2/hook_start_race_client.py), run `hook start --session <s> --query <asks>` at the
# same moment; then their 4 `hook end --session <s>` at the same moment. The check, every round: every start exits 0 and
# says nothing on its standard error; the room, read back as the person, holds 4 open turns, one a session, each its
# own (its session and its asks); exactly one names no parent, and every other names a parent that stands in the room;
# every end exits 0 silent and keeps the turn its OWN start opened, Complete, with what it said and no other session's.
# One line: "hook_start_race: green (...)" or "hook_start_race: red (<the first answer not expected>)"; lines
# "passed: ..." come before it. --keep leaves the host's folder. Exit 0 green, 1 red, 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
# shellcheck source=../m1/lib.sh
. "$ROOT/tools/m1/lib.sh"
# shellcheck source=seat.sh
. "$HERE/seat.sh"
while [ $# -gt 0 ]; do
  case "$1" in
    --keep) M1_KEEP=1; shift ;;
    *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;;
  esac
done
exec < /dev/null
m1_config
M1_HOST_B=""
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
T=$(mktemp -d /tmp/m2-hook-start-race.XXXXXX)
trap m1_cleanup EXIT

ROUNDS=5
SESSIONS=4
# what `hook start` writes first in the turn it opens (hosts/node/src/hook.rs, OPENED)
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

# ---- the person and its one key, made by the Owner (as tools/m2/turn_sessions.sh makes them)
M2_INVITE='{"kind":"Agent","label":"lead","lasts":86400000,"by_link":false,"asks_account":false}'
M2_ACCEPT='{"invitation":"@INVITATION@"}'
M2_ROLE='{"holder":{"kind":"Person","id":"@PERSON@"},"role":"member","reach":"Vault"}'
M2_NAME_AGENT='{"agent":"@PERSON@","machine":"@MACHINE@","moved_from":null}'
M2_ADD='{"room":"@ROOM@","who":"@PERSON@","history":"Full","role":null}'
LEAD=""; KA=""
make_person() {
  ask "people.invite of an agent" "$T/inv" oa call people.invite "$M2_INVITE" || return 1
  local inv; inv=$(jget "$T/inv" invitation) || { WHY="people.invite answered no invitation: $(first "$T/inv")"; return 1; }
  LEAD=$(jget "$T/inv" person) || { WHY="people.invite answered no person: $(first "$T/inv")"; return 1; }
  ask "people.accept of the agent's invitation" "$T/acc" oa call people.accept "$(fill "$M2_ACCEPT" INVITATION "$inv")" || return 1
  ask "grant.give_role of member to the person" "$T/role" oa call grant.give_role "$(fill "$M2_ROLE" PERSON "$LEAD")" || return 1
  [ "$(jget "$T/role" answer)" = done ] || { WHY="grant.give_role of member to the person did not answer done: $(first "$T/role")"; return 1; }
  ask "machine.name_agent of the person for this machine" "$T/named" oa call machine.name_agent "$(fill "$M2_NAME_AGENT" PERSON "$LEAD" MACHINE "$A_MACHINE")" || return 1
  [ "$(jget "$T/named" answer)" = done ] || { WHY="machine.name_agent of the person did not answer done: $(first "$T/named")"; return 1; }
  KA=$T/lead
  ask "\`key new <folder> --person <person>\`" "$T/key" oa key new "$KA" --person "$LEAD" || return 1
  local enrol; enrol=$(jget "$T/key" args_raw) || { WHY="\`key new --person\` printed no args_raw: $(first "$T/key")"; return 1; }
  local call; call="m2-hook-start-race-enrol-$(basename "$T")"
  oa call people.enrol_key --call "$call" --args-raw "$enrol" > "$T/a.enrol" 2> "$T/a.enrol.err" \
    || { WHY="people.enrol_key of the person's key was refused: $(first "$T/a.enrol.err" "$T/a.enrol")"; return 1; }
  case "$(jget "$T/a.enrol" answer)" in
    done) ;;
    held) owners_confirm "$call" "$enrol" || return 1 ;;
    *) WHY="people.enrol_key of the person's key answered neither done nor held: $(first "$T/a.enrol")"; return 1 ;;
  esac
  passed "the person ${LEAD:0:12} with one key: let in, the role member, its machine named, its key enrolled"
}

# room_of <r>: round r's fresh place (drawn by \`id\`) and an empty room there with the person in it; RP, RR
RP=""; RR=""
room_of() {
  local r=$1
  ask "\`id\` on A (round $r's place)" "$T/place$r" oa id || return 1
  RP=$(head -1 "$T/place$r"); [ -n "$RP" ] || { WHY="\`id\` on A drew no place for round $r"; return 1; }
  ask "scope.make_room of round $r" "$T/rm$r" oa call scope.make_room --place "$RP" "$M1_MAKE_ROOM" || return 1
  RR=$(room_made "$T/rm$r") || { WHY="scope.make_room of round $r did not answer done with a room: $(first "$T/rm$r")"; return 1; }
  ask "scope.add_to_room of the person, round $r" "$T/add$r" oa call scope.add_to_room --place "$RP" "$(fill "$M2_ADD" ROOM "$RR" PERSON "$LEAD")" || return 1
  [ "$(jget "$T/add$r" answer)" = done ] || { WHY="scope.add_to_room of the person in round $r did not answer done: $(first "$T/add$r")"; return 1; }
}

# as_lead <args...>: the program, in a session that holds only the person's key folder and the path of the seats' side
as_lead() { ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$T/a.seat" timeout "${M1_CALL_SECS:-60}" "$M1_PROGRAM" --as "$KA" "$@" ); }
# client <word> <round> [<room file>]: the barrier and the read-back of hook_start_race_client.py; WHY its why when red
client() {
  python3 -I "$HERE/hook_start_race_client.py" "$1" "$T/plan$2.json" ${3:+"$3"} > "$T/$1$2.json" 2> "$T/$1$2.err" && return 0
  WHY="round $2, $1: $(python3 -I -c 'import json, sys; print(json.load(open(sys.argv[1]))["why"])' "$T/$1$2.json" 2>/dev/null || first "$T/$1$2.err" "$T/$1$2.json")"; return 1
}
read_room() {  # read_room <out>: the round's room read back as the person
  ask "talk.read.room as the person" "$1" as_lead call talk.read.room --place "$RP" "{\"room\":\"$RR\",\"after\":null,\"rows\":null}"
}

FORKS=0; SLOWEST=0
round() {
  local r=$1
  room_of "$r" || return 1
  python3 -I - "$T/plan$r.json" "$M1_PROGRAM" "$T/a.seat" "$KA" "$RP" "$RR" "$T" "$LEAD" "$M2_OPENED" "$r" "$SESSIONS" <<'PY' || { WHY="the plan of round $r is not written"; return 1; }
import json, sys
out, program, door, key, place, room, tmp, person, opened, r, n = sys.argv[1:12]
sessions = [{"session": "race-r%s-s%d" % (r, k),
             "ask": "round %s session %d: read page %d of the receipt scan and keep its lines" % (r, k, k),
             "said": "round %s session %d kept %d lines of page %d" % (r, k, 40 + k, k)} for k in range(1, int(n) + 1)]
json.dump({"program": program, "door": door, "key": key, "place": place, "room": room, "tmp": tmp, "secs": 60,
           "person": person, "opened": opened, "sessions": sessions}, open(out, "w"))
PY
  client start "$r" || return 1
  read_room "$T/opened$r.room" || return 1
  client opened "$r" "$T/opened$r.room" || return 1
  # the ends are told which turn each start opened, and close them at the same moment
  python3 -I -c 'import json, sys; p = json.load(open(sys.argv[1])); p["turns"] = json.load(open(sys.argv[2]))["turns"]; json.dump(p, open(sys.argv[1], "w"))' "$T/plan$r.json" "$T/opened$r.json" || { WHY="round $r: the opened turns are not read"; return 1; }
  client end "$r" || return 1
  python3 -I -c 'import json, sys; p = json.load(open(sys.argv[1])); p["kept"] = json.load(open(sys.argv[2]))["kept"]; json.dump(p, open(sys.argv[1], "w"))' "$T/plan$r.json" "$T/end$r.json" || { WHY="round $r: the kept turns are not read"; return 1; }
  read_room "$T/closed$r.room" || return 1
  client closed "$r" "$T/closed$r.room" || return 1
  local forks secs
  read -r forks secs < <(python3 -I -c 'import json, sys; o = json.load(open(sys.argv[1])); s = json.load(open(sys.argv[2])); print(o["forks"], max(s["secs"]))' "$T/opened$r.json" "$T/start$r.json")
  FORKS=$((FORKS + forks))
  SLOWEST=$(python3 -I -c 'import sys; print(max(float(sys.argv[1]), float(sys.argv[2])))' "$SLOWEST" "$secs")
  passed "round $r, room ${RR:0:12} at a place of its own: $SESSIONS starts at once exited 0 silent, $SESSIONS open turns one a session (one root, every other after a turn of the room, $forks beside the head), $SESSIONS ends at once each closed its own (slowest start ${secs} s)"
}

hook_start_race() {
  build || return 1
  need_a && need_pack notes && need_pack talk || return 1
  make_person || return 1
  local r
  for r in $(seq 1 "$ROUNDS"); do round "$r" || return 1; done
  WHY="$ROUNDS rounds of $SESSIONS sessions under one key started at the same moment in an empty room: every start exited 0 silent, each room held $SESSIONS open turns one a session, one root and every other after a turn of the room ($FORKS beside the head in all), each end closed its own turn only; slowest start ${SLOWEST} s"
}

WHY=""
if hook_start_race; then echo "hook_start_race: green ($WHY)"; exit 0; else echo "hook_start_race: red (${WHY:-no answer})"; exit 1; fi
