#!/usr/bin/env bash
# ask_answer_closes.sh: AN ANSWER MADE WITH THE PRINTED ROOM KIT CLOSES ITS ASK AND OPENS NONE (row ask-answer-closes;
# M2-18 of the batch read of M2: the kit's answer, tools/m2/attach.sh M2_ANSWER, names the ask's message and addresses
# its asker, and talk.read.asks listed that answer as a new open ask of the asker). On ONE machine only: host A, the
# machine it runs on.
#   [M1_PROGRAM=<oneiron>] bash tools/m2/ask_answer_closes.sh [--keep]
# With no M1_PROGRAM, the program of this tree is built as tools/m2/room_newest.sh builds it. Its own vault on A, started
# with the seats' side of the door (tools/m2/seat.sh), the pack talk installed; it touches no trial vault and no vault of
# the lane. The Owner makes a room and a seat (an agent let in, the role member, its machine named, in the room, its key
# made and enrolled), as step 3 makes the company's lead. The seat asks the Owner in the room (talk.turn.post addressed
# to him, at the seats' side with its own key); the Owner's open asks list it; the Owner answers with M2_ANSWER of
# attach.sh, filled as the kit prints it; then the Owner's open asks hold no ask and the seat's open asks hold no ask (the
# answer is no question); a turn of the Owner that addresses the seat and answers nothing is the seat's open ask. Then
# the booked check of the batch read, as written (with M1_PROGRAM named it is skipped: it builds this tree):
# the test m2_batch_talk_asks of host-home, the_kit_answer_to_a_room_ask_leaves_a_new_open_ask_of_the_asker. One line:
# "ask_answer_closes: green (...)" or "ask_answer_closes: red (<the first answer that was not the expected one>)"; lines
# "passed: ..." come before it. --keep leaves A's folders. Exit 0 green, 1 red, 2 usage.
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
BUILT=no
T=$(mktemp -d /tmp/m2-ask-answer-closes.XXXXXX)
trap m1_cleanup EXIT

# the kit's answer, exactly as attach.sh prints it (its other definitions are not needed here)
M2_ANSWER=$(sed -n "s/^M2_ANSWER='\(.*\)'\$/\1/p" "$HERE/attach.sh")
NAME=${M2_SEAT_NAME:-seat}
M2_INVITE='{"kind":"Agent","label":"@NAME@","lasts":86400000,"by_link":false,"asks_account":false}'
M2_ACCEPT='{"invitation":"@INVITATION@"}'
M2_ROLE='{"holder":{"kind":"Person","id":"@PERSON@"},"role":"member","reach":"Vault"}'
M2_NAME_AGENT='{"agent":"@PERSON@","machine":"@MACHINE@","moved_from":null}'
M2_ROOM_ADD='{"room":"@ROOM@","who":"@PERSON@","history":"Full","role":null}'
# a turn: the room, its thread and head, the message it answers, the people it addresses
M2_TURN='{"placing":{"room":"@ROOM@","thread":@THREAD@,"head":@HEAD@,"answers":@ANSWERS@,"addressed":@TO@,"once_for":null,"continues":null,"regenerates":null,"started_session":null},"parts":[{"text":"@TEXT@","quote":null}],"end":"Complete"}'
ASK_TEXT="how many receipt pages should one turn read"
ANSWER_TEXT="8 at a time, and stop at the first unclear line"
BACK_TEXT="and which model reads them"
SEAT=""; KA=""; ROOM=""; TURN=""; MESSAGE=""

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
  BUILT=yes
}

# as_a <args...>: the program in a session that holds only the seat's key folder and the path of the seats' side
as_a() { ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$T/a.seat" timeout "${M1_CALL_SECS:-60}" "$M1_PROGRAM" --as "$KA" "$@" ); }

# make_seat: the Owner's acts at A's door: the agent invited and let in, its role member, its machine named, it added to
# the room, its key made and enrolled. No key is copied anywhere: this check runs on A alone.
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
  local call; call="m2-ask-answer-closes-enrol-$(basename "$T")"
  oa call people.enrol_key --call "$call" --args-raw "$enrol" > "$T/a.enrol" 2> "$T/a.enrol.err" \
    || { WHY="people.enrol_key of the seat's key on A was refused: $(first "$T/a.enrol.err" "$T/a.enrol")"; return 1; }
  case "$(jget "$T/a.enrol" answer)" in
    done) ;;
    held) owners_confirm "$call" "$enrol" || return 1 ;;
    *) WHY="people.enrol_key of the seat's key on A answered neither done nor held: $(first "$T/a.enrol")"; return 1 ;;
  esac
  passed "the seat ${SEAT:0:12} on A: let in, the role member, its machine named, in the room, its key enrolled"
}

# post <seat|owner> <name> <args>: talk.turn.post; TURN and MESSAGE are the new turn and its first message
post() {
  local who=$1 out=$T/$2
  case "$who" in
    seat) as_a call talk.turn.post --place "$PLACE" "$3" ;;
    owner) oa call talk.turn.post --place "$PLACE" "$3" ;;
  esac > "$out" 2> "$out.err" || { WHY="talk.turn.post ($2) by the $who on A was refused: $(first "$out.err" "$out")$(missing_of "$out.err" "$out")"; return 1; }
  [ "$(jget "$out" answer)" = done ] || { WHY="talk.turn.post ($2) by the $who on A did not answer done: $(first "$out")"; return 1; }
  TURN=$(unwrap < "$out" > "$out.json" && jget "$out.json" turn) || { WHY="talk.turn.post ($2) by the $who on A answered no turn: $(first "$out")"; return 1; }
  MESSAGE=$(python3 -I -c 'import json, sys; print(json.load(open(sys.argv[1]))["messages"][0])' "$out.json" 2>/dev/null) \
    || { WHY="talk.turn.post ($2) by the $who on A answered no message: $(first "$out")"; return 1; }
}

# asks_of <seat|owner> <name>: the turns of that person's open asks (talk.read.asks), one line, in the vault's order
ASKS=""
asks_of() {
  local who=$1 out=$T/$2
  case "$who" in
    seat) as_a call talk.read.asks --place "$PLACE" null ;;
    owner) oa call talk.read.asks --place "$PLACE" null ;;
  esac > "$out" 2> "$out.err" || { WHY="talk.read.asks by the $who on A was refused: $(first "$out.err" "$out")$(missing_of "$out.err" "$out")"; return 1; }
  ASKS=$(python3 -I -c '
import json, sys
d = json.load(open(sys.argv[1]))
if d.get("answer") != "done": sys.exit(1)
print(" ".join(a["turn"] for a in d["output"]["asks"]))' "$out" 2>/dev/null) \
    || { WHY="talk.read.asks by the $who on A did not answer done with a list of asks: $(first "$out")"; return 1; }
}

ask_answer_closes() {
  [ -n "$M2_ANSWER" ] || { WHY="tools/m2/attach.sh defines no M2_ANSWER on one line"; return 1; }
  build || return 1
  need_a && need_pack talk || return 1
  ask "scope.make_room on A" "$T/rm" oa call scope.make_room --place "$PLACE" "$M1_MAKE_ROOM" || return 1
  ROOM=$(room_made "$T/rm") || { WHY="scope.make_room on A did not answer done with a room: $(first "$T/rm")"; return 1; }
  make_seat || return 1
  # the seat asks the Owner
  post seat ask "$(fill "$M2_TURN" ROOM "$ROOM" THREAD null HEAD null ANSWERS null TO "[{\"Person\":\"$OWNER\"}]" TEXT "$ASK_TEXT")" || return 1
  local q=$TURN qm=$MESSAGE
  asks_of owner asks1 || return 1
  [ "$ASKS" = "$q" ] || { WHY="the Owner's open asks are not the seat's one ask ${q:0:12}: [$ASKS]"; return 1; }
  asks_of seat asks1.seat || return 1
  [ -z "$ASKS" ] || { WHY="the seat has open asks before anyone addressed it: [$ASKS]"; return 1; }
  passed "the seat's ask ${q:0:12} is the Owner's one open ask, and the seat has none"
  # the Owner answers with the kit's M2_ANSWER, filled as attach.sh's kit fills it (@ROOM@ and @PERSON@ by the kit,
  # TURN, MESSAGE and ANSWER by whoever answers)
  local answer; answer=$(fill "$M2_ANSWER" ROOM "$ROOM" PERSON "$SEAT")
  answer=${answer//\"TURN\"/\"$q\"}; answer=${answer//\"MESSAGE\"/\"$qm\"}; answer=${answer//\"ANSWER\"/\"$ANSWER_TEXT\"}
  post owner answer "$answer" || return 1
  local an=$TURN
  asks_of owner asks2 || return 1
  [ -z "$ASKS" ] || { WHY="after the kit's answer ${an:0:12} the Owner's open asks are not empty: [$ASKS]"; return 1; }
  asks_of seat asks2.seat || return 1
  [ -z "$ASKS" ] || { WHY="the kit's answer ${an:0:12} stands as a new open ask of the seat that asked: [$ASKS]"; return 1; }
  passed "the kit's answer ${an:0:12} closed the ask, and neither the Owner nor the seat has an open ask"
  # a turn that addresses the seat and answers nothing is its ask
  post owner back "$(fill "$M2_TURN" ROOM "$ROOM" THREAD null HEAD "\"$q\"" ANSWERS null TO "[{\"Person\":\"$SEAT\"}]" TEXT "$BACK_TEXT")" || return 1
  local b=$TURN
  asks_of seat asks3.seat || return 1
  [ "$ASKS" = "$b" ] || { WHY="the Owner's question ${b:0:12} to the seat, which answers nothing, is not the seat's one open ask: [$ASKS]"; return 1; }
  passed "a turn ${b:0:12} that addresses the seat and answers nothing is the seat's one open ask"
  # the booked check of the batch read, as written, when this tree's program was built here
  if [ "$BUILT" = yes ]; then
    ( cd "$ROOT" && PATH=$HOME/.cargo/bin:$PATH && cargo test -q --locked -p host-home --test m2_batch_talk_asks \
        the_kit_answer_to_a_room_ask_leaves_a_new_open_ask_of_the_asker -- --exact ) > "$T/booked.log" 2>&1 \
      || { WHY="the booked check m2_batch_talk_asks the_kit_answer_to_a_room_ask_leaves_a_new_open_ask_of_the_asker failed: $(grep -m1 -E 'panicked|^error' "$T/booked.log" | cut -c1-240)"; return 1; }
    passed "the booked check m2_batch_talk_asks the_kit_answer_to_a_room_ask_leaves_a_new_open_ask_of_the_asker"
  fi
}

WHY=""
if ask_answer_closes; then
  echo "ask_answer_closes: green (in its own vault: the seat asked the Owner, the Owner answered with the kit's M2_ANSWER, the ask closed and the answer is no open ask of the seat; a turn that answers nothing is still an ask$( [ "$BUILT" = yes ] && echo "; the booked check passed"))"; exit 0
else echo "ask_answer_closes: red (${WHY:-no answer})"; exit 1; fi
