#!/usr/bin/env bash
# room_newest_door.sh: A SEAT READS A ROOM NEWEST FIRST AND BY HEADERS ALONE AT ITS DOOR (row hole-room-newest-door), on
# ONE machine only: host A, the machine it runs on.
#   [M1_PROGRAM=<oneiron>] bash tools/m2/room_newest_door.sh [--keep]
# With no M1_PROGRAM, the program of this tree is built as tools/m2/room_headers.sh builds it. Its own vault on A,
# started with the seats' side of the door (tools/m2/seat.sh), the pack talk installed (tools/m1/lib.sh). The Owner makes
# a room and a seat of the role member, as ja-ocr's lead has it, in the room (as tools/m2/room_headers.sh does). Then the
# seat's MCP server, with ONEIRON_REPLY_BUDGET=8000 as the lead's, is spoken to by tools/m2/room_newest_door_client.py:
# the seat posts 12 turns of 8 KiB of Japanese text each; tools/list names both arguments of talk_read_room (order,
# limit), output.head and the walk back by talk_read_turn and follows; ONE call (order NewestFirst, limit 0, rows 10)
# comes back whole in one part, no reply_more, holding the 10 newest turn ids newest to oldest, each header with its
# at, seat, follows, bytes and first 60 characters and no body; its next_after gives the 2 older ones; head and
# talk_read_turn with follows walk back; rows 0 is refused with its code and its words and names limit after them; the
# read with neither argument gives the 12 turns oldest first, whole, as before. One line: "room_newest_door: green
# (...)" or "room_newest_door: red (<the first answer that was not the expected one>)"; lines "passed: ..." come
# before it. --keep leaves A's folders. Exit 0 green, 1 red, 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
# shellcheck source=../m1/lib.sh
. "$HERE/../m1/lib.sh"
# shellcheck source=seat.sh
. "$HERE/seat.sh"
while [ $# -gt 0 ]; do
  case "$1" in
    --keep) M1_KEEP=1; shift ;;
    *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;;
  esac
done
# No input of its own: the MCP server it starts reads its standard input from the client, not the caller's.
exec < /dev/null
m1_config
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
T=$(mktemp -d /tmp/m2-room-newest-door.XXXXXX)
trap m1_cleanup EXIT

NAME=${M2_SEAT_NAME:-seat}
M2_INVITE='{"kind":"Agent","label":"@NAME@","lasts":86400000,"by_link":false,"asks_account":false}'
M2_ACCEPT='{"invitation":"@INVITATION@"}'
M2_ROLE='{"holder":{"kind":"Person","id":"@PERSON@"},"role":"member","reach":"Vault"}'
M2_NAME_AGENT='{"agent":"@PERSON@","machine":"@MACHINE@","moved_from":null}'
M2_ROOM_ADD='{"room":"@ROOM@","who":"@PERSON@","history":"Full","role":null}'
SEAT=""; KA=""; ROOM=""

# build: M1_PROGRAM, the program of this tree, when none is named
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

# make_seat: the Owner's acts at A's door: the agent invited and let in, its role member, its machine named, its key
# made and enrolled, and it added to the room. No key is copied anywhere: this check runs on A alone.
make_seat() {
  ask "people.invite of an agent on A" "$T/inv" oa call people.invite "$(fill "$M2_INVITE" NAME "$NAME")" || return 1
  local inv; inv=$(unwrap < "$T/inv" > "$T/inv.json" && jget "$T/inv.json" invitation) || { WHY="people.invite on A answered no invitation: $(first "$T/inv")"; return 1; }
  SEAT=$(jget "$T/inv.json" person) || { WHY="people.invite on A answered no person: $(first "$T/inv")"; return 1; }
  ask "people.accept of the agent's invitation on A" "$T/acc" oa call people.accept "$(fill "$M2_ACCEPT" INVITATION "$inv")" || return 1
  [ "$(jget "$T/acc" answer)" = done ] || { WHY="people.accept on A did not answer done: $(first "$T/acc")"; return 1; }
  ask "grant.give_role of member to the seat on A" "$T/role" oa call grant.give_role "$(fill "$M2_ROLE" PERSON "$SEAT")" || return 1
  [ "$(jget "$T/role" answer)" = done ] || { WHY="grant.give_role of member to the seat on A did not answer done: $(first "$T/role")"; return 1; }
  ask "machine.name_agent of the seat for machine ${A_MACHINE:0:12} on A" "$T/named" oa call machine.name_agent "$(fill "$M2_NAME_AGENT" PERSON "$SEAT" MACHINE "$A_MACHINE")" || return 1
  [ "$(jget "$T/named" answer)" = done ] || { WHY="machine.name_agent of the seat on A did not answer done: $(first "$T/named")"; return 1; }
  ask "scope.add_to_room of the seat on A" "$T/added" oa call scope.add_to_room --place "$PLACE" "$(fill "$M2_ROOM_ADD" ROOM "$ROOM" PERSON "$SEAT")" || return 1
  [ "$(jget "$T/added" answer)" = done ] || { WHY="scope.add_to_room of the seat on A did not answer done: $(first "$T/added")"; return 1; }
  KA=$T/seat
  ask "\`key new <folder> --person <seat>\` on A" "$T/key" oa key new "$KA" --person "$SEAT" || return 1
  local enrol; enrol=$(jget "$T/key" args_raw) || { WHY="\`key new --person\` on A printed no args_raw: $(first "$T/key")"; return 1; }
  local call; call="m2-room-newest-door-enrol-$(basename "$T")"
  oa call people.enrol_key --call "$call" --args-raw "$enrol" > "$T/a.enrol" 2> "$T/a.enrol.err" \
    || { WHY="people.enrol_key of the seat's key on A was refused: $(first "$T/a.enrol.err" "$T/a.enrol")"; return 1; }
  case "$(jget "$T/a.enrol" answer)" in
    done) ;;
    held) owners_confirm "$call" "$enrol" || return 1 ;;
    *) WHY="people.enrol_key of the seat's key on A answered neither done nor held: $(first "$T/a.enrol")"; return 1 ;;
  esac
  passed "the seat ${SEAT:0:12} on A: let in, the role member, its machine named, in the room, its key enrolled"
}

said() { python3 -I -c 'import json, sys; d = json.load(open(sys.argv[1])); print(d.get(sys.argv[2], ""))' "$1" "$2" 2>/dev/null; }

room_newest_door() {
  build || return 1
  need_a && need_pack talk || return 1
  ask "scope.make_room on A" "$T/rm" oa call scope.make_room --place "$PLACE" "$M1_MAKE_ROOM" || return 1
  ROOM=$(room_made "$T/rm") || { WHY="scope.make_room on A did not answer done with a room: $(first "$T/rm")"; return 1; }
  make_seat || return 1
  local out=$T/mcp.seat why
  python3 -I "$HERE/room_newest_door_client.py" --room "$ROOM" --person "$SEAT" --place "$PLACE" --turn "$(fill "$M1_TURN" THREAD null HEAD null)" \
    -- env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$T/a.seat" ONEIRON_REPLY_BUDGET=8000 "$M1_PROGRAM" --as "$KA" mcp > "$out" 2> "$out.err"
  if [ "$(said "$out" ok)" != True ]; then
    why=$(said "$out" why)
    WHY="over MCP on A as the seat: ${why:-the client printed no answer: $(first "$out")}${why:+$( [ -s "$out.err" ] && echo " (the server said: $(first "$out.err"))")}"; return 1
  fi
  passed "over MCP on A as the seat: $(said "$out" line)"
}

WHY=""
if room_newest_door; then
  echo "room_newest_door: green (as a seat through its MCP server with the reply budget 8000 in its own vault: one call newest first with headers alone and rows 10 came whole in one part with the 10 newest of 12 turns of 8 KiB, newest to oldest; next_after gave the 2 older; tools/list names order, limit, head and the walk back by talk_read_turn and follows; rows 0 refused in its words, then names limit; neither argument reads as before)"; exit 0
else echo "room_newest_door: red (${WHY:-no answer})"; exit 1; fi
