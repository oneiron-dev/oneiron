#!/usr/bin/env bash
# post_handle_addressee.sh: A ROOM POST ADDRESSED BY HANDLE REACHES THAT HANDLE OR IS REFUSED BY NAME (row
# post-handle-addressee; M2-19 of the batch read of M2: a post addressed by a typed handle was taken and addressed
# nobody, because the room's roster carried no handles). On ONE machine only: host A, the machine it runs on.
#   [M1_PROGRAM=<oneiron>] bash tools/m2/post_handle_addressee.sh [--keep]
# With no M1_PROGRAM, the program of this tree is built. Its own vault on A (first person "Ann"), started with the seats'
# side of the door (tools/m2/seat.sh), the pack talk installed; it touches no trial vault and no vault of the lane. The
# Owner makes a room and a seat as tools/m2/room_newest.sh does (an agent "@NAME@" let in, the role member, its machine
# named, in the room, its key made and enrolled). A member's handle is the name People shows for them. Then:
#   (1) the seat posts a turn addressed to the handle "@Ann": it is the Owner's open ask (talk.read.asks);
#   (2) the Owner posts a turn addressed to the seat's handle: it is the seat's open ask, read as the seat;
#   (3) the Owner posts to a handle nobody in the room carries: refused talk.not_in_room, its text names the handle,
#       and the Owner's open asks are as they were.
# Then the booked check of the batch read, as written (the test m2_batch_talk_asks of the package host-home,
# an_ask_addressed_by_the_handle_a_person_is_named_by_is_that_persons_open_ask), in a vault of its own.
# One line: "post_handle_addressee: green (...)" or "post_handle_addressee: red (<the first answer not expected>)";
# lines "passed: ..." come before it. --keep leaves A's folders. Exit 0 green, 1 red, 2 usage.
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
exec < /dev/null
m1_config
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
T=$(mktemp -d /tmp/m2-post-handle.XXXXXX)
trap m1_cleanup EXIT

NAME=${M2_SEAT_NAME:-lead-seat}
NOBODY=nobody-carries-this
M2_INVITE='{"kind":"Agent","label":"@NAME@","lasts":86400000,"by_link":false,"asks_account":false}'
M2_ACCEPT='{"invitation":"@INVITATION@"}'
M2_ROLE='{"holder":{"kind":"Person","id":"@PERSON@"},"role":"member","reach":"Vault"}'
M2_NAME_AGENT='{"agent":"@PERSON@","machine":"@MACHINE@","moved_from":null}'
M2_ROOM_ADD='{"room":"@ROOM@","who":"@PERSON@","history":"Full","role":null}'
# a turn in the room after HEAD, addressed to one typed handle
M2_TO_HANDLE='{"placing":{"room":"@ROOM@","thread":null,"head":@HEAD@,"answers":null,"addressed":[{"Handle":"@HANDLE@"}],"once_for":null,"continues":null,"regenerates":null,"started_session":null},"parts":[{"text":"@TEXT@","quote":null}],"end":"Complete"}'
SEAT=""; KA=""; ROOM=""; HEAD=null

build() {
  [ -z "$M1_PROGRAM" ] || return 0
  ( cd "$ROOT" && PATH=$HOME/.cargo/bin:$PATH && cargo build -q -p host-node && cargo build -q -p host-home ) > "$T/build.log" 2>&1 \
    || { WHY="the program of this tree does not build: $(grep -m1 -E '^error' "$T/build.log" | cut -c1-200)"; return 1; }
  M1_PROGRAM=$ROOT/target/debug/oneiron
  [ -x "$M1_PROGRAM" ] || { WHY="the build left no program target/debug/oneiron"; return 1; }
}

as_a() { ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$T/a.seat" timeout "${M1_CALL_SECS:-60}" "$M1_PROGRAM" --as "$KA" "$@" ); }

# make_seat: the Owner's acts at A's door: the agent invited under NAME and let in, its role member, its machine named,
# it added to the room, its key made and enrolled. No key is copied anywhere: this check runs on A alone.
make_seat() {
  ask "people.invite of an agent on A" "$T/inv" oa call people.invite "$(fill "$M2_INVITE" NAME "$NAME")" || return 1
  local inv; inv=$(unwrap < "$T/inv" > "$T/inv.json" && jget "$T/inv.json" invitation) || { WHY="people.invite on A answered no invitation: $(first "$T/inv")"; return 1; }
  SEAT=$(jget "$T/inv.json" person) || { WHY="people.invite on A answered no person: $(first "$T/inv")"; return 1; }
  ask "people.accept of the agent's invitation on A" "$T/acc" oa call people.accept "$(fill "$M2_ACCEPT" INVITATION "$inv")" || return 1
  [ "$(jget "$T/acc" answer)" = done ] || { WHY="people.accept on A did not answer done: $(first "$T/acc")"; return 1; }
  ask "grant.give_role of member to the seat on A" "$T/role" oa call grant.give_role "$(fill "$M2_ROLE" PERSON "$SEAT")" || return 1
  [ "$(jget "$T/role" answer)" = done ] || { WHY="grant.give_role of member to the seat on A did not answer done: $(first "$T/role")"; return 1; }
  ask "machine.name_agent of the seat on A" "$T/named" oa call machine.name_agent "$(fill "$M2_NAME_AGENT" PERSON "$SEAT" MACHINE "$A_MACHINE")" || return 1
  [ "$(jget "$T/named" answer)" = done ] || { WHY="machine.name_agent of the seat on A did not answer done: $(first "$T/named")"; return 1; }
  ask "scope.add_to_room of the seat on A" "$T/added" oa call scope.add_to_room --place "$PLACE" "$(fill "$M2_ROOM_ADD" ROOM "$ROOM" PERSON "$SEAT")" || return 1
  [ "$(jget "$T/added" answer)" = done ] || { WHY="scope.add_to_room of the seat on A did not answer done: $(first "$T/added")"; return 1; }
  KA=$T/seat
  ask "\`key new <folder> --person <seat>\` on A" "$T/key" oa key new "$KA" --person "$SEAT" || return 1
  local enrol; enrol=$(jget "$T/key" args_raw) || { WHY="\`key new --person\` on A printed no args_raw: $(first "$T/key")"; return 1; }
  local call; call="m2-post-handle-enrol-$(basename "$T")"
  oa call people.enrol_key --call "$call" --args-raw "$enrol" > "$T/a.enrol" 2> "$T/a.enrol.err" \
    || { WHY="people.enrol_key of the seat's key on A was refused: $(first "$T/a.enrol.err" "$T/a.enrol")"; return 1; }
  case "$(jget "$T/a.enrol" answer)" in
    done) ;;
    held) owners_confirm "$call" "$enrol" || return 1 ;;
    *) WHY="people.enrol_key of the seat's key on A answered neither done nor held: $(first "$T/a.enrol")"; return 1 ;;
  esac
  passed "the seat ${SEAT:0:12} on A, let in as \"$NAME\": the role member, its machine named, in the room, its key enrolled"
}

# asks_hold <file> <turn>: the talk.read.asks answer lists the turn among its open asks (exit 1: it does not)
asks_hold() { python3 -I -c '
import json, sys
d = json.load(open(sys.argv[1]))
asks = (d.get("output") or {}).get("asks") or []
turns = [a.get("turn") for a in asks if isinstance(a, dict)]
print(len(turns))
sys.exit(0 if sys.argv[2] in turns else 1)' "$1" "$2"; }
turn_of() { python3 -I -c 'import json, sys; d = json.load(open(sys.argv[1])); o = d["output"]; print(o["turn"]); print(json.dumps(o["head"]))' "$1"; }

# post_by <who> <out> <handle> <text>: talk.turn.post in the room after HEAD, addressed to the handle; TURN and HEAD set
post_by() {
  local who=$1 out=$2 args; args=$(fill "$M2_TO_HANDLE" ROOM "$ROOM" HEAD "$HEAD" HANDLE "$3" TEXT "$4")
  if [ "$who" = owner ]; then oa call talk.turn.post --place "$PLACE" "$args" > "$out" 2> "$out.err"
  else as_a call talk.turn.post --place "$PLACE" "$args" > "$out" 2> "$out.err"; fi
  [ "$(jget "$out" answer)" = done ] || { WHY="talk.turn.post by the $who addressed to \"$3\" did not answer done: $(first "$out" "$out.err")"; return 1; }
  { read -r TURN; read -r HEAD; } < <(turn_of "$out") && [ -n "$TURN" ] || { WHY="talk.turn.post by the $who answered no turn: $(first "$out")"; return 1; }
}

post_handle() {
  build || return 1
  need_a && need_pack talk || return 1
  ask "scope.make_room on A" "$T/rm" oa call scope.make_room --place "$PLACE" "$M1_MAKE_ROOM" || return 1
  ROOM=$(room_made "$T/rm") || { WHY="scope.make_room on A did not answer done with a room: $(first "$T/rm")"; return 1; }
  make_seat || return 1
  local n
  # (1) the seat asks the Owner by the name the Owner carries
  post_by seat "$T/p1" "@Ann" "the receipts of March are read; which batch comes next?" || return 1
  local t1=$TURN
  ask "talk.read.asks of the Owner on A" "$T/asks1" oa call talk.read.asks --place "$PLACE" null || return 1
  n=$(asks_hold "$T/asks1" "$t1") || { WHY="(1) the seat's turn addressed to \"@Ann\" is not among the Owner's $n open asks: $(first "$T/asks1")"; return 1; }
  passed "(1) the seat's turn ${t1:0:12} addressed to \"@Ann\" is the Owner's open ask (of $n)"
  # (2) the Owner asks the seat by the name it was let in under
  post_by owner "$T/p2" "@$NAME" "the April batch is yours; stop at the first unclear line" || return 1
  local t2=$TURN
  as_a call talk.read.asks --place "$PLACE" null > "$T/asks2" 2> "$T/asks2.err" || { WHY="talk.read.asks as the seat was refused: $(first "$T/asks2.err" "$T/asks2")"; return 1; }
  n=$(asks_hold "$T/asks2" "$t2") || { WHY="(2) the Owner's turn addressed to \"@$NAME\" is not among the seat's $n open asks: $(first "$T/asks2")"; return 1; }
  passed "(2) the Owner's turn ${t2:0:12} addressed to \"@$NAME\" is the seat's open ask, read as the seat (of $n)"
  # (3) a handle nobody in the room carries is refused by name, and no ask is made
  oa call talk.turn.post --place "$PLACE" "$(fill "$M2_TO_HANDLE" ROOM "$ROOM" HEAD "$HEAD" HANDLE "@$NOBODY" TEXT "who reads the May batch?")" > "$T/p3" 2> "$T/p3.err"
  [ "$(jget "$T/p3" answer)" != done ] || { WHY="(3) a post addressed to \"@$NOBODY\", which nobody in the room carries, answered done: $(first "$T/p3")"; return 1; }
  local seen
  seen=$(python3 -I -c '
import json, sys
d = json.load(open(sys.argv[1]))
data = d.get("data") or {}
word, why = data.get("word"), data.get("why") or ""
if word != "talk.not_in_room": sys.exit(f"refused {word!r}, not talk.not_in_room: {json.dumps(d)[:300]}")
if not why.endswith(": " + sys.argv[2]): sys.exit(f"the refusal does not name the handle {sys.argv[2]}: {why[:300]}")
print(why)' "$T/p3" "$NOBODY" 2> "$T/p3.why") || { WHY="(3) a post addressed to \"@$NOBODY\": $(first "$T/p3.why" "$T/p3" "$T/p3.err")"; return 1; }
  ask "talk.read.asks of the Owner on A" "$T/asks3" oa call talk.read.asks --place "$PLACE" null || return 1
  local before after
  before=$(asks_hold "$T/asks1" "$t1"); after=$(asks_hold "$T/asks3" "$t1") || { WHY="(3) after the refusal the Owner's open asks lost the seat's ask: $(first "$T/asks3")"; return 1; }
  [ "$before" = "$after" ] || { WHY="(3) the refused post changed the Owner's open asks from $before to $after"; return 1; }
  passed "(3) a post addressed to \"@$NOBODY\" is refused talk.not_in_room: \"$(cut -c1-160 <<< "$seen")\"; the Owner's open asks stay $after"
  # the booked check of the batch read (M2-19), as written
  ( cd "$ROOT" && PATH=$HOME/.cargo/bin:$PATH && timeout 900 cargo test -q --locked -p host-home --test m2_batch_talk_asks an_ask_addressed_by_the_handle_a_person_is_named_by_is_that_persons_open_ask -- --exact ) > "$T/booked.log" 2>&1 \
    || { WHY="the booked check an_ask_addressed_by_the_handle_a_person_is_named_by_is_that_persons_open_ask: $(grep -m1 -E 'panicked|error|FAILED' "$T/booked.log" | cut -c1-240)"; return 1; }
  grep -q "test result: ok. 1 passed" "$T/booked.log" || { WHY="the booked check ran no test: $(tail -3 "$T/booked.log" | tr '\n' ' ' | cut -c1-240)"; return 1; }
  passed "the booked check an_ask_addressed_by_the_handle_a_person_is_named_by_is_that_persons_open_ask: 1 passed"
}

WHY=""
if post_handle; then
  echo "post_handle_addressee: green (a turn addressed by a typed handle is the open ask of the one room member who carries it, the seat's to the Owner and the Owner's to the seat; a handle nobody in the room carries is refused talk.not_in_room naming it; the booked check of M2-19 passes as written)"; exit 0
else echo "post_handle_addressee: red (${WHY:-no answer})"; exit 1; fi
