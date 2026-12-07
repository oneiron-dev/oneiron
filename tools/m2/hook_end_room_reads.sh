#!/usr/bin/env bash
# hook_end_room_reads.sh: ONE TURN'S END READS THE ROOM ONCE, NOT ONCE PER PAGE (finding 2 of the batch read of M2:
# turn and resumption, the door's fair service).
#   [M1_PROGRAM=<oneiron>] bash tools/m2/hook_end_room_reads.sh [--keep]
# With no M1_PROGRAM, the program of this tree is built as tools/m2/idle.sh builds it. Its OWN vault and host on this
# machine (tools/m1/lib.sh, tools/m2/seat.sh); it touches no trial vault. A proxy (tools/m2/door_count.py) stands
# between the seat's session and the seats' door and logs every request. The Owner makes a person with a key of its
# own and two rooms, and sets `talk.read.room_page_max` to 1 (so a page is one turn and the count is the room's
# length, not a page size). The person, as the seat:
#   room A: six turns started and ended, then a seventh started (open); its `hook end` through the proxy
#   room B: one turn started (open); its `hook end` through the proxy
# and the proxy's log is counted for each end. The check: the two ends make the same number of `talk.read.room`
# requests (the newest page holds the open turn), and that number is one. Observed: the end pages from the oldest
# turn to the newest, so the two counts differ by the room's length. The room is also read back: each end kept its
# own turn, Complete.
# One line: "hook end room reads: green (...)" or "hook end room reads: red (<the first answer not expected>)";
# lines "passed: ..." come before it. --keep leaves the host's folder. Exit 0 green, 1 red, 2 usage.
# q44 (one room a place): room B is made at a place of its own, drawn for it, where the person is also given the role
# member and where its hooks in room B speak; every assertion stays.
# q52 (default while asked): room A is read back newest first, since a page is one turn and the oldest page holds
# turn a1, not the end's; every assertion stays.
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
T=$(mktemp -d /tmp/m2-hook-end-reads.XXXXXX)
PROXY_PID=""
cleanup() {
  [ -n "$PROXY_PID" ] && kill "$PROXY_PID" 2>/dev/null && wait "$PROXY_PID" 2>/dev/null
  m1_cleanup
}
trap cleanup EXIT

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

# ---- the person, made by the Owner (as tools/m2/turn_end.sh makes it)
M2_INVITE='{"kind":"Agent","label":"lead","lasts":86400000,"by_link":false,"asks_account":false}'
M2_ACCEPT='{"invitation":"@INVITATION@"}'
M2_ROLE='{"holder":{"kind":"Person","id":"@PERSON@"},"role":"member","reach":"Vault"}'
M2_NAME_AGENT='{"agent":"@PERSON@","machine":"@MACHINE@","moved_from":null}'
M2_ADD='{"room":"@ROOM@","who":"@PERSON@","history":"Full","role":null}'
M2_PAGE_SET='{"key":"talk.read.room_page_max","place":"Vault","value":{"Int":1}}'
M2_ROLE_AT='{"holder":{"kind":"Person","id":"@PERSON@"},"role":"member","reach":{"At":@PLACE@}}'
LEAD=""; KA=""; ROOM_A=""; ROOM_B=""; PLACE_B=""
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
  local call; call="m2-hook-end-reads-enrol-$(basename "$T")"
  oa call people.enrol_key --call "$call" --args-raw "$enrol" > "$T/a.enrol" 2> "$T/a.enrol.err" \
    || { WHY="people.enrol_key of the person's key was refused: $(first "$T/a.enrol.err" "$T/a.enrol")"; return 1; }
  case "$(jget "$T/a.enrol" answer)" in
    done) ;;
    held) owners_confirm "$call" "$enrol" || return 1 ;;
    *) WHY="people.enrol_key of the person's key answered neither done nor held: $(first "$T/a.enrol")"; return 1 ;;
  esac
  local n
  for n in A B; do
    local sp=$PLACE
    if [ "$n" = B ]; then
      ask "\`id\` (the place of room B)" "$T/sp" oa id || return 1
      sp=$(head -1 "$T/sp"); PLACE_B=$sp
      ask "grant.give_role of member at room B's place" "$T/role.sp" oa call grant.give_role "$(fill "$M2_ROLE_AT" PERSON "$LEAD" PLACE "$sp")" || return 1
      [ "$(jget "$T/role.sp" answer)" = done ] || { WHY="grant.give_role at room B's place did not answer done: $(first "$T/role.sp")"; return 1; }
    fi
    ask "scope.make_room ($n)" "$T/rm.$n" oa call scope.make_room --place "$sp" "$M1_MAKE_ROOM" || return 1
    local room; room=$(room_made "$T/rm.$n") || { WHY="scope.make_room ($n) did not answer done with a room: $(first "$T/rm.$n")"; return 1; }
    ask "scope.add_to_room of the person ($n)" "$T/add.$n" oa call scope.add_to_room --place "$sp" "$(fill "$M2_ADD" ROOM "$room" PERSON "$LEAD")" || return 1
    [ "$(jget "$T/add.$n" answer)" = done ] || { WHY="scope.add_to_room of the person ($n) did not answer done: $(first "$T/add.$n")"; return 1; }
    [ "$n" = A ] && ROOM_A=$room || ROOM_B=$room
  done
  passed "the person ${LEAD:0:12}: let in, the role member, its machine named, its key enrolled, in rooms ${ROOM_A:0:12} and ${ROOM_B:0:12}"
}

# owner_settle <out> <args>: an Owner setting.set of talk.read.room_page_max, confirmed by hand when it is held
owner_settle() {
  local out=$1 args=$2 name; name="m2-hook-end-reads-page-$(basename "$T")"
  ask "setting.set of talk.read.room_page_max" "$out" oa call setting.set --call "$name" "$args" || return 1
  [ "$(jget "$out" answer)" = held ] || return 0
  local id effect
  id=$(held_ask "$out" setting.set) || { WHY="setting.set of talk.read.room_page_max was held with no receipt of its hold: $(first "$out")"; return 1; }
  ask "checkin.open_asks on A" "$T/a.asks" oa call checkin.open_asks null || return 1
  effect=$(ask_effect "$T/a.asks" "$id") || { WHY="checkin.open_asks on A does not show the ask ${id:0:12} of the held setting: $(first "$T/a.asks")"; return 1; }
  ask "checkin.answer on A" "$T/a.confirm" oa call checkin.answer "$(fill "$M1_CONFIRM" ASK "$id" EFFECT "$effect")" || return 1
  [ "$(jget "$T/a.confirm" answer)" = done ] || { WHY="checkin.answer on A did not take the Owner's yes to the ask ${id:0:12}: $(first "$T/a.confirm")"; return 1; }
  local i
  for i in $(seq 1 30); do
    ask "setting.set of talk.read.room_page_max, the same call told again" "$out" oa call setting.set --call "$name" "$args" || return 1
    [ "$(jget "$out" answer)" = done ] && return 0
    sleep 1
  done
  WHY="setting.set of talk.read.room_page_max is still held 30 s after checkin.answer took the Owner's yes: $(first "$out")"; return 1
}

# as_lead <door> <args...>: the program as the person, at the seats' door (or the proxy in front of it)
as_lead() { local door=$1; shift; ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$door" timeout "${M1_CALL_SECS:-60}" "$M1_PROGRAM" --as "$KA" "$@" ); }
# place_of <room>: the place the room was made at (q44)
place_of() { if [ "$1" = "$ROOM_B" ]; then echo "$PLACE_B"; else echo "$PLACE"; fi; }
start_recall() {  # <name> <room> <asks>
  as_lead "$T/a.seat" hook start --query "$3" --place "$(place_of "$2")" --room "$2" > "$T/$1.start" 2> "$T/$1.start.err"
  [ ! -s "$T/$1.start.err" ] || { WHY="hook start of $1 said: $(first "$T/$1.start.err")"; return 1; }
}
end_turn() {  # <name> <room> <asks> <said> <door>
  printf 'asked: %s\ndone and said: %s\n' "$3" "$4" | as_lead "$5" hook end --place "$(place_of "$2")" --room "$2" > "$T/$1.end" 2> "$T/$1.end.err"
  [ ! -s "$T/$1.end.err" ] || { WHY="hook end of $1 said: $(first "$T/$1.end.err")"; return 1; }
  KEPT=$(sed -n 's/^kept turn \([^ ]*\) in room .*/\1/p' "$T/$1.end" | head -1)
  [ -n "$KEPT" ] || { WHY="hook end of $1 printed no 'kept turn <id> in room': $(first "$T/$1.end")"; return 1; }
}
# reads_of <log>: how many requests in the log read the room
reads_of() { grep -c $'^call\ttalk.read.room$' "$1" 2>/dev/null || true; }

hook_end_room_reads() {
  build || return 1
  need_a && need_pack notes && need_pack talk || return 1
  make_person || return 1
  owner_settle "$T/page" "$M2_PAGE_SET" || return 1
  ask "setting.read of talk.read.room_page_max on A" "$T/page.read" oa call setting.read '"talk.read.room_page_max"' || return 1
  [ "$(jget "$T/page.read" value | tr -dc '0-9')" = 1 ] || { WHY="talk.read.room_page_max does not read 1 after setting.set: $(first "$T/page.read")"; return 1; }
  passed "talk.read.room_page_max reads 1: a page is one turn, so the request count is the room's length"
  # the proxy in front of the seats' door
  python3 -I "$HERE/door_count.py" "$T/a.proxy" "$T/a.seat" "$T/requests" > "$T/proxy.log" 2>&1 & PROXY_PID=$!
  local i
  for i in $(seq 1 60); do [ -S "$T/a.proxy" ] && break; kill -0 "$PROXY_PID" 2>/dev/null || break; sleep 0.5; done
  [ -S "$T/a.proxy" ] || { WHY="the door proxy (tools/m2/door_count.py) did not open $T/a.proxy in 30 s: $(first "$T/proxy.log")"; return 1; }
  # room B: one turn, opened and ended through the proxy
  start_recall b1 "$ROOM_B" "look at page 5 for stamps over the text" || return 1
  : > "$T/requests"
  end_turn b1 "$ROOM_B" "look at page 5 for stamps over the text" "page 5 read: 12 lines under a stamp" "$T/a.proxy" || return 1
  local one; one=$(reads_of "$T/requests")
  passed "room B (one turn): the end made $one talk.read.room request(s) at the door"
  # room A: six turns completed, a seventh opened, and the end through the proxy
  for i in 1 2 3 4 5 6; do
    start_recall "a$i" "$ROOM_A" "read page $i of the receipt scan" || return 1
    end_turn "a$i" "$ROOM_A" "read page $i of the receipt scan" "page $i read: 41 lines kept" "$T/a.seat" || return 1
  done
  start_recall a7 "$ROOM_A" "read page 7 of the receipt scan" || return 1
  : > "$T/requests"
  end_turn a7 "$ROOM_A" "read page 7 of the receipt scan" "page 7 read: 41 lines kept" "$T/a.proxy" || return 1
  local many; many=$(reads_of "$T/requests")
  passed "room A (seven turns): the end made $many talk.read.room request(s) at the door"
  [ "$one" = 1 ] || { WHY="the end of a one-turn room made $one talk.read.room requests, not one: the newest page holds the open turn and one read gives it"; return 1; }
  [ "$many" = "$one" ] || { WHY="the end of a seven-turn room made $many talk.read.room requests where the one-turn room's made $one: the end pages from the oldest turn to the newest, so its calls at the door grow with the room (the hook's harness timeout is 30-60 s, docs/ops/attach.md:71)"; return 1; }
  # and each end kept its own turn, Complete, read back as the person
  ask "talk.read.room as the person (room A)" "$T/roomA" as_lead "$T/a.seat" call talk.read.room --place "$PLACE" "{\"room\":\"$ROOM_A\",\"after\":null,\"rows\":null,\"order\":\"NewestFirst\"}" || return 1
  python3 -I - "$T/roomA" "$T/a7.end" "$M2_OPENED" "$LEAD" <<'PY' || { WHY="read back as the person: $T/roomA"; return 1; }
import json, sys
room = json.load(open(sys.argv[1]))
kept = open(sys.argv[2]).read().split()
turn = kept[2] if len(kept) > 2 else ""
flat = lambda s: " ".join((s or "").split())
turns = [t for t in room["output"]["turns"] if t["turn"] == turn] if room.get("answer") == "done" else []
if len(turns) != 1 or turns[0]["end"] != "Complete" or turns[0]["row"]["end"] != "Complete":
    print("the turn the end kept (%s) is not one turn of the room, Complete on its row and its end: %s" % (turn[:12], json.dumps(room)[:400])); sys.exit(1)
if not flat(turns[0]["messages"][0].get("text") or "").startswith(sys.argv[3]):
    print("the kept turn is not the turn the start opened: %s" % json.dumps(turns[0])[:400]); sys.exit(1)
print("room A's newest turn %s is Complete on its row and its end, and carries its ask" % turn[:12])
PY
  WHY="one turn's end made $one talk.read.room request; seven turns' end made $many (the newest page holds the open turn)"
  passed "$WHY"
}

WHY=""
if hook_end_room_reads; then echo "hook end room reads: green ($WHY)"; exit 0; else echo "hook end room reads: red (${WHY:-no answer})"; exit 1; fi
