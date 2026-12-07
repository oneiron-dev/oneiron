#!/usr/bin/env bash
# one_room_a_place.sh: A PLACE HOLDS ONE ROOM (row scope-one-room-a-place; q43). Its OWN vault on two machines (A is the
# machine it runs on, B is reached by ssh at M1_HOST_B, as tools/m1/lib.sh makes them); it touches no standing vault.
#   [M1_PROGRAM=<oneiron>] [M1_HOST_B=<ssh name>] bash tools/m2/one_room_a_place.sh [--keep]
# With no M1_PROGRAM, the program of this tree is built. On A alone, the Owner at A's door:
#   (1) makes a room at the vault's place, then a second room there: it is refused scope.place_has_a_room, its words name
#       the place as `id` printed it, the room that stands there and the way out (draw a place), and nothing is written
#       (the refusal's receipt changes no row of Scope: the Gate's commit of a refusal keeps its receipt alone);
#   (2) draws a new place (`id`) and makes a room there: done.
# Then B joins, and two seats are made as tools/m2/attach.sh makes a company's lead (each an agent with a place of its
# own, the role member there, its room there, its own key on A and on B):
#   (3) seat one posts a turn in its room on A and seat two in its room on B; once both turns have reached both machines
#       (the Owner reads them there), each seat reads its own room's turn and not the other's: seat one on A reads its
#       room (its turn, not seat two's) and is given no turn of seat two's room; seat two the same on B.
# One line: "one_room_a_place: green (...)" or "one_room_a_place: red (<the first answer not expected>)"; lines
# "passed: ..." come before it. --keep leaves both hosts' folders. Exit 0 green, 1 red, 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
# shellcheck source=attach.sh
. "$HERE/attach.sh"
# shellcheck source=seat.sh
. "$HERE/seat.sh"
while [ $# -gt 0 ]; do
  case "$1" in
    --keep) M1_KEEP=1; shift ;;
    *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;;
  esac
done
# No input of its own: an ssh to B would read the caller's.
exec < /dev/null
m1_config
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
T=$(mktemp -d /tmp/m2-one-room.XXXXXX)
trap m1_cleanup EXIT

TEXT_ONE="seat one reads the walnut receipts in its own room"
TEXT_TWO="seat two reads the quince ledgers in its own room"

# build: M1_PROGRAM, the program of this tree, when none is named
build() {
  [ -z "$M1_PROGRAM" ] || return 0
  local pkg="" bin=""
  read -r pkg bin < <(python3 -I -c 'import sys, tomllib; t = tomllib.load(open(sys.argv[1], "rb")); p = t["package"]["name"]; b = [x.get("name", p) for x in t.get("bin", [])]; print(p, b[0] if b else p)' "$ROOT/hosts/home/Cargo.toml" 2>/dev/null)
  [ -n "$pkg" ] || { WHY="no M1_PROGRAM, and this tree has no program of hosts/home to build"; return 1; }
  ( cd "$ROOT" && PATH=$HOME/.cargo/bin:$PATH && cargo build -q -p "$pkg" ) > "$T/build.log" 2>&1 \
    || { WHY="the program of this tree does not build: $(grep -m1 -E '^error' "$T/build.log" | cut -c1-200)"; return 1; }
  M1_PROGRAM=$ROOT/target/debug/$bin
  [ -x "$M1_PROGRAM" ] || { WHY="the build left no program target/debug/$bin"; return 1; }
}

# refused_by_name <file> <room> <place>: the printed refusal is scope.place_has_a_room, names the place as given and the
# room that stands there and the way out, and its receipt (if any) changes no row
refused_by_name() { python3 -I -c '
import json, sys
d = json.load(open(sys.argv[1])); room, place = sys.argv[2], sys.argv[3]
data = d.get("data") or {}
why = data.get("why") or ""
word = data.get("word")
if word != "scope.place_has_a_room": sys.exit(f"refused {word!r}, not scope.place_has_a_room: {json.dumps(d)[:300]}")
if room not in why: sys.exit(f"the refusal does not name the room {room[:12]} that stands at the place: {why[:300]}")
if place not in why: sys.exit(f"the refusal does not name the place as `id` printed it: {why[:300]}")
if "draw a place" not in why: sys.exit(f"the refusal does not name the way out (draw a place): {why[:300]}")
receipt = data.get("receipt")
if not isinstance(receipt, dict): sys.exit(f"the refusal carries no receipt to show what it wrote: {json.dumps(d)[:300]}")
changed = receipt.get("changed") or []
scope = [c for c in changed if str(c.get("table", "")).startswith("scope.")]
if scope: sys.exit(f"the refusal receipt shows a row of Scope written: {json.dumps(scope)[:300]}")
print(json.dumps({"why": why, "tables": sorted({str(c.get("table")) for c in changed})}))' "$@"; }

# one_place: (1) and (2), at A's door with A alone
one_place() {
  ask "scope.make_room at the vault's place on A" "$T/rm0" oa call scope.make_room --place "$PLACE" "$M1_MAKE_ROOM" || return 1
  local room0; room0=$(room_made "$T/rm0") || { WHY="scope.make_room at the vault's place did not answer done with a room: $(first "$T/rm0")"; return 1; }
  local seen why tables
  oa call scope.make_room --place "$PLACE" "$M1_MAKE_ROOM" > "$T/rm1" 2> "$T/rm1.err"
  [ "$(jget "$T/rm1" answer)" != done ] || { WHY="a second scope.make_room at the vault's place, where the room ${room0:0:12} stands, answered done: $(first "$T/rm1")"; return 1; }
  seen=$(refused_by_name "$T/rm1" "$room0" "$PLACE" 2> "$T/rm1.why") || { WHY="a second scope.make_room at the vault's place: $(first "$T/rm1.why" "$T/rm1" "$T/rm1.err")"; return 1; }
  why=$(jget <(echo "$seen") why); tables=$(python3 -I -c 'import json, sys; print(", ".join(json.loads(sys.argv[1])["tables"]) or "none")' "$seen")
  passed "(1) a second room at the vault's place, where the room ${room0:0:12} stands, is refused scope.place_has_a_room; its receipt writes no row of Scope (the refusal's own receipt rows: $tables): \"$(cut -c1-200 <<< "$why")...\""
  ask "\`id\` on A (a new place)" "$T/p2" oa id || return 1
  local p2; p2=$(head -1 "$T/p2"); [ -n "$p2" ] && [ "$p2" != "$PLACE" ] || { WHY="\`id\` on A drew no new place: $(first "$T/p2")"; return 1; }
  ask "scope.make_room at a newly drawn place on A" "$T/rm2" oa call scope.make_room --place "$p2" "$M1_MAKE_ROOM" || return 1
  local room2; room2=$(room_made "$T/rm2") || { WHY="scope.make_room at a newly drawn place did not answer done with a room: $(first "$T/rm2")"; return 1; }
  passed "(2) a room at a newly drawn place is made: ${room2:0:12}"
  S1="the second room at the vault's place refused scope.place_has_a_room, naming the place and the room ${room0:0:12}, no row of Scope written (the refusal's receipt: $tables); a room at a newly drawn place made (${room2:0:12})"
}

# seat <name>: attached as a company; its LEAD, COMPANY (place), ROOM, KA and KB kept under its name
declare -A S_LEAD S_PLACE S_ROOM S_KA S_KB
# The Owner's acts of tools/m2/attach.sh's attach, without its registration of the kinds plan, decision and result (they
# are registered for the whole vault, so a second attach in one vault is refused notes.refused_by_rule): its own place,
# the agent with the role member there and no further, both machines named for it, its key enrolled and copied to B, its
# room at its place with it added.
seat() {
  local name=$1 m inv enrol call
  KA=$FA/lead-$name; KB=$TB/lead-$name
  ask "\`id\` on A (seat $name's own place)" "$T/place.$name" oa id || return 1
  COMPANY=$(head -1 "$T/place.$name"); [ -n "$COMPANY" ] || { WHY="\`id\` on A drew no place for seat $name"; return 1; }
  ask "people.invite of seat $name on A" "$T/inv" oa call people.invite "$(fill "$M2_INVITE" NAME "$name")" || return 1
  inv=$(unwrap < "$T/inv" > "$T/inv.json" && jget "$T/inv.json" invitation) || { WHY="people.invite on A answered no invitation: $(first "$T/inv")"; return 1; }
  LEAD=$(jget "$T/inv.json" person) || { WHY="people.invite on A answered no person: $(first "$T/inv")"; return 1; }
  ask "people.accept of seat $name's invitation on A" "$T/acc" oa call people.accept "$(fill "$M2_ACCEPT" INVITATION "$inv")" || return 1
  ask "grant.give_role of member at seat $name's place on A" "$T/role" oa call grant.give_role "$(fill "$M2_ROLE" PERSON "$LEAD" PLACE "$COMPANY")" || return 1
  [ "$(jget "$T/role" answer)" = done ] || { WHY="grant.give_role of member at seat $name's place on A did not answer done: $(first "$T/role")"; return 1; }
  for m in "$A_MACHINE" "$B_MACHINE"; do
    ask "machine.name_agent of seat $name for machine ${m:0:12} on A" "$T/named.$m" oa call machine.name_agent "$(fill "$M2_NAME_AGENT" PERSON "$LEAD" MACHINE "$m")" || return 1
    [ "$(jget "$T/named.$m" answer)" = done ] || { WHY="machine.name_agent of seat $name for machine ${m:0:12} on A did not answer done: $(first "$T/named.$m")"; return 1; }
  done
  ask "\`key new <folder> --person <seat $name>\` on A" "$T/key" oa key new "$KA" --person "$LEAD" || return 1
  chmod 700 "$KA"
  enrol=$(jget "$T/key" args_raw) || { WHY="\`key new --person\` on A printed no args_raw: $(first "$T/key")"; return 1; }
  call="m2-one-room-$name-${LEAD:0:12}"
  oa call people.enrol_key --call "$call" --args-raw "$enrol" > "$T/a.enrol" 2> "$T/a.enrol.err" \
    || { WHY="people.enrol_key of seat $name's key on A was refused: $(first "$T/a.enrol.err" "$T/a.enrol")"; return 1; }
  case "$(jget "$T/a.enrol" answer)" in
    done) ;;
    held) owners_confirm "$call" "$enrol" >&2 || return 1 ;;
    *) WHY="people.enrol_key of seat $name's key on A answered neither done nor held: $(first "$T/a.enrol")"; return 1 ;;
  esac
  ask "scope.make_room at seat $name's place on A" "$T/rm.$name" oa call scope.make_room --place "$COMPANY" "$M1_MAKE_ROOM" || return 1
  ROOM=$(room_made "$T/rm.$name") || { WHY="scope.make_room at seat $name's place did not answer done with a room: $(first "$T/rm.$name")"; return 1; }
  ask "scope.add_to_room of seat $name on A" "$T/add" oa call scope.add_to_room --place "$COMPANY" "$(fill "$M2_ROOM_ADD" ROOM "$ROOM" PERSON "$LEAD")" || return 1
  [ "$(jget "$T/add" answer)" = done ] || { WHY="scope.add_to_room of seat $name on A did not answer done: $(first "$T/add")"; return 1; }
  if [ -n "$M1_HOST_B" ]; then
    scp -q -r -p -o BatchMode=yes "$KA" "$M1_HOST_B:$KB" 2> "$T/kb.err" || { WHY="seat $name's key folder does not copy to B: $(first "$T/kb.err")"; return 1; }
  else cp -a "$KA" "$KB"; fi
  speaks a 30 && speaks b 60 || return 1
  S_LEAD[$1]=$LEAD; S_PLACE[$1]=$COMPANY; S_ROOM[$1]=$ROOM; S_KA[$1]=$KA; S_KB[$1]=$KB
  passed "the seat $1 made: the agent ${LEAD:0:12}, its own place, its room ${ROOM:0:12} there; its key speaks on A and on B"
}
as_seat() {  # as_seat <name> <a|b> <args...>: the program as that seat on that machine, at the seats' side
  local name=$1 side=$2; shift 2
  LEAD=${S_LEAD[$name]}; KA=${S_KA[$name]}; KB=${S_KB[$name]}
  "lead_$side" "$@"
}
read_room_by() {  # read_room_by <out> <who: owner|seat name> <a|b> <room's seat name>: talk.read.room of that seat's room
  local out=$1 who=$2 side=$3 of=$4 args; args=$(fill "$M2_ROOM_READ" ROOM "${S_ROOM[$of]}" AFTER null)
  if [ "$who" = owner ]; then
    if [ "$side" = a ]; then oa call talk.read.room --place "${S_PLACE[$of]}" "$args"; else ob --as "$TB/ann" call talk.read.room --place "${S_PLACE[$of]}" "$args"; fi
  else as_seat "$who" "$side" call talk.read.room --place "${S_PLACE[$of]}" "$args"; fi > "$out" 2> "$out.err"
}
# landed <a|b> <seat name> <text>: the Owner reads that seat's room on that machine with the text in it (90 s)
landed() {
  local i out=$T/owner.$1.$2
  for i in $(seq 1 90); do
    read_room_by "$out" owner "$1" "$2" && grep -q -F -- "$3" "$out" && return 0
    sleep 1
  done
  WHY="the turn of the seat $2 is not read by the Owner in its room on ${1^^} 90 s after its post: $(first "$out.err" "$out")"; return 1
}

two_seats() {
  PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
  pack_in notes && pack_in talk && seat one && seat two || return 1
  [ "${S_PLACE[one]}" != "${S_PLACE[two]}" ] || { WHY="the two seats were given one place"; return 1; }
  as_seat one a call talk.turn.post --place "${S_PLACE[one]}" "$(fill "$M1_TURN" ROOM "${S_ROOM[one]}" THREAD null HEAD null TEXT "$TEXT_ONE")" > "$T/post.one" 2> "$T/post.one.err" \
    && [ "$(jget "$T/post.one" answer)" = done ] || { WHY="talk.turn.post by seat one in its room on A was not done: $(first "$T/post.one.err" "$T/post.one")"; return 1; }
  as_seat two b call talk.turn.post --place "${S_PLACE[two]}" "$(fill "$M1_TURN" ROOM "${S_ROOM[two]}" THREAD null HEAD null TEXT "$TEXT_TWO")" > "$T/post.two" 2> "$T/post.two.err" \
    && [ "$(jget "$T/post.two" answer)" = done ] || { WHY="talk.turn.post by seat two in its room on B was not done: $(first "$T/post.two.err" "$T/post.two")"; return 1; }
  passed "seat one posted a turn in its room on A, seat two in its room on B"
  landed a one "$TEXT_ONE" && landed a two "$TEXT_TWO" && landed b one "$TEXT_ONE" && landed b two "$TEXT_TWO" || return 1
  passed "the Owner reads both turns, each in its own room, on A and on B"
  local me other side text other_text out
  for me in one two; do
    [ "$me" = one ] && { other=two; side=a; text=$TEXT_ONE; other_text=$TEXT_TWO; } || { other=one; side=b; text=$TEXT_TWO; other_text=$TEXT_ONE; }
    out=$T/seat.$me.own
    read_room_by "$out" "$me" "$side" "$me" || { WHY="talk.read.room of its own room by seat $me on ${side^^} was refused: $(first "$out.err" "$out")"; return 1; }
    grep -q -F -- "$text" "$out" || { WHY="seat $me reading its own room on ${side^^} is not given its own turn: $(first "$out")"; return 1; }
    ! grep -q -F -- "$other_text" "$out" || { WHY="seat $me reading its own room on ${side^^} is given seat $other's turn: $(first "$out")"; return 1; }
    out=$T/seat.$me.other
    read_room_by "$out" "$me" "$side" "$other"
    ! grep -q -F -- "$other_text" "$out" "$out.err" || { WHY="seat $me reading seat $other's room on ${side^^} is given seat $other's turn: $(first "$out")"; return 1; }
    passed "seat $me on ${side^^} reads its own room's turn and not seat $other's (its read of seat $other's room: $(head -c 120 "$out.err" "$out" | tr '\n' ' ' | cut -c1-120))"
  done
}

one_room_a_place() {
  build || return 1
  need_a && need_pack notes && need_pack talk || return 1
  one_place || return 1
  need_b || return 1
  two_seats || return 1
  if [ -z "$M1_HOST_B" ]; then
    WHY="$S1; two seats each read their own room's turn and not the other's, on two hosts ON THIS MACHINE; no second machine: M1_HOST_B is not set (nor in $M1_CONF_FILE)"; return 1
  fi
  WHY="its own vault ${A_VAULT:0:12} on A and B ($M1_HOST_B): $S1; two seats, each with a place of its own and its room there (${S_ROOM[one]:0:12}, ${S_ROOM[two]:0:12}), posted a turn each (one on A, one on B), and each reads its own room's turn and not the other's"
}

WHY=""; S1=""
if one_room_a_place; then echo "one_room_a_place: green ($WHY)"; exit 0
else echo "one_room_a_place: red (${WHY:-no answer})"; exit 1; fi
