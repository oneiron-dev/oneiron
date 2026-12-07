#!/usr/bin/env bash
# turn_on_b.sh: A SEAT OPENS ITS TURN IN THE ROOM FROM THE SECOND HOST AFTER TURNS MADE ON THE FIRST (row talk-head-on-b;
# found by hole-recall-newest, q45: on B `hook start` as a seat was refused talk.shape_refused "nonempty conversation requires a
# Parent", because B, which holds the room's turns but no head row of its own, read the head as null). On two machines: host A,
# the machine it runs on; host B by ssh at M1_HOST_B (unset: a second host on this machine, and the check stays red), as in
# tools/m1.
#   [M1_PROGRAM=<oneiron>] [M1_HOST_B=<ssh name>] bash tools/m2/turn_on_b.sh [--keep]
# With no M1_PROGRAM, the program of this tree is built as tools/m2/recall_newest.sh builds it. Its OWN vault on A and B
# (tools/m1/lib.sh; never the trial vault or the lane's), both started with the seats' side of the door (tools/m2/seat.sh), the
# packs notes and talk. The Owner makes a room and a seat as ja-ocr's lead is made (an agent let in, the role member, both
# machines named for it, its key enrolled, in the room). Then, as the seat with its key folder and the hook lines as
# tools/m2/attach.sh prints them: on A a kept turn (hook start, hook end) and then an open turn (hook start), A's head;
# once B holds that turn, `hook start` on B exits 0 with nothing on its standard error and its turn follows A's head; `hook
# end` on B keeps that turn; A reads the turns in that order; then a turn on A (hook start, hook end) follows B's.
# One line: "turn_on_b: green (...)" or "turn_on_b: red (<the first answer not expected>)"; lines "passed: ..." come before it.
# --keep leaves both hosts' folders. Exit 0 green, 1 red, 2 usage.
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
# No input of its own: each ssh to B would read the caller's standard input.
exec < /dev/null
m1_config
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
T=$(mktemp -d /tmp/m2-turn-on-b.XXXXXX)
trap m1_cleanup EXIT

M2_INVITE='{"kind":"Agent","label":"lead","lasts":86400000,"by_link":false,"asks_account":false}'
M2_ACCEPT='{"invitation":"@INVITATION@"}'
M2_ROLE='{"holder":{"kind":"Person","id":"@PERSON@"},"role":"member","reach":"Vault"}'
M2_NAME_AGENT='{"agent":"@PERSON@","machine":"@MACHINE@","moved_from":null}'
M2_ROOM_ADD='{"room":"@ROOM@","who":"@PERSON@","history":"Full","role":null}'
M2_KIND='{"kind":"@KIND@","name":"@NAME@","extraction":"allowed","level":"vault","retention":"durable","archive_after_days":null}'
QUERY="the vertical scans of the order"
SEAT=""; KA=""; KB=""; ROOM=""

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

# as_a / as_b <args...>: the program as the seat, in a session that holds only its key folder and the path of the seats' side
as_a() { ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$T/a.seat" timeout "${M1_CALL_SECS:-60}" "$M1_PROGRAM" --as "$KA" "$@" ); }
as_b() {
  local q; q=$(printf '%q ' "$@")
  on_b "cd $TB && env -i PATH=/usr/bin:/bin ONEIRON_DOOR=$TB/b.seat timeout ${M1_CALL_SECS:-60} $TB/o --as $KB $q"
}
# hook_on <a|b> <start|end> <out> <words> [said]: a hook line on that host as tools/m2/attach.sh prints it, with the hooks'
# four variables; its standard output in <out>, its standard error in <out>.err, its exit code in <out>.rc
hook_on() {
  local side=$1 which=$2 out=$3 words=$4 said=${5:-} rc
  if [ "$side" = a ]; then
    local four=(ONEIRON_DOOR="$T/a.seat" ONEIRON_AS="$KA" ONEIRON_PLACE="$PLACE" ONEIRON_ROOM="$ROOM")
    if [ "$which" = start ]; then
      ( cd "$T" && env -i PATH=/usr/bin:/bin "${four[@]}" timeout "${M1_CALL_SECS:-120}" "$M1_PROGRAM" hook start --query "$words" ) > "$out" 2> "$out.err"
    else
      printf 'asked: %s\ndone and said: %s\n' "$words" "$said" | ( cd "$T" && env -i PATH=/usr/bin:/bin "${four[@]}" timeout "${M1_CALL_SECS:-120}" "$M1_PROGRAM" hook end ) > "$out" 2> "$out.err"
    fi
    rc=$?
  else
    local four; four="ONEIRON_DOOR=$TB/b.seat ONEIRON_AS=$KB ONEIRON_PLACE=$(printf '%q' "$PLACE") ONEIRON_ROOM=$ROOM"
    if [ "$which" = start ]; then
      on_b "cd $TB && env -i PATH=/usr/bin:/bin $four timeout ${M1_CALL_SECS:-120} $TB/o hook start --query $(printf '%q' "$words") > $TB/hook.out 2> $TB/hook.err; echo \$? > $TB/hook.rc"
    else
      printf 'asked: %s\ndone and said: %s\n' "$words" "$said" | on_b "cd $TB && env -i PATH=/usr/bin:/bin $four timeout ${M1_CALL_SECS:-120} $TB/o hook end > $TB/hook.out 2> $TB/hook.err; echo \$? > $TB/hook.rc"
    fi
    on_b "cat $TB/hook.out" > "$out"; on_b "cat $TB/hook.err" > "$out.err"; rc=$(on_b "cat $TB/hook.rc")
  fi
  echo "${rc:-none}" > "$out.rc"
}
# room_on <a|b> <out>: talk.read.room as the seat on that host
room_on() {
  local args="{\"room\":\"$ROOM\",\"after\":null,\"rows\":null}"
  if [ "$1" = a ]; then as_a call talk.read.room --place "$PLACE" "$args" > "$2" 2> "$2.err"; else as_b call talk.read.room --place "$PLACE" "$args" > "$2" 2> "$2.err"; fi
}
# turns_of <file>: the page's turns, oldest first, one line each: <turn> <follows> <end> <author>; then a line "head <id>"
turns_of() { python3 -I -c '
import json, sys
d = json.load(open(sys.argv[1]))
if d.get("answer") != "done": sys.exit(1)
o = d["output"]
for t in o["turns"]:
    print(t["turn"], t["row"].get("follows") or "none", t["end"], t["row"]["author"])
print("head", o.get("head") or "none")' "$1" 2>/dev/null; }
# field <file> <turn> <n>: field n (2 follows, 3 end, 4 author) of a turn in a page; head <file>: the page's head
field() { turns_of "$1" | awk -v t="$2" -v n="$3" '$1 == t { print $n }'; }
head_of() { turns_of "$1" | awk '$1 == "head" { print $2 }'; }
ids_of() { turns_of "$1" | awk '$1 != "head" { print $1 }' | tr '\n' ' ' | sed 's/ $//'; }
# kept_turn <file>: the turn `hook end` printed it kept
kept_turn() { sed -n 's/^kept turn \([0-9a-f]*\) in room .*/\1/p' "$1"; }
# clean <out> <what>: the hook exited 0 with nothing on its standard error
clean() {
  [ "$(cat "$1.rc")" = 0 ] || { WHY="$2 gave exit $(cat "$1.rc"): $(first "$1.err" "$1")"; return 1; }
  ! grep -q . "$1.err" || { WHY="$2 said on its standard error: $(first "$1.err")"; return 1; }
}

make_seat() {
  ask "people.invite of an agent on A" "$T/inv" oa call people.invite "$M2_INVITE" || return 1
  local inv; inv=$(unwrap < "$T/inv" > "$T/inv.json" && jget "$T/inv.json" invitation) || { WHY="people.invite on A answered no invitation: $(first "$T/inv")"; return 1; }
  SEAT=$(jget "$T/inv.json" person) || { WHY="people.invite on A answered no person: $(first "$T/inv")"; return 1; }
  ask "people.accept of the agent's invitation on A" "$T/acc" oa call people.accept "$(fill "$M2_ACCEPT" INVITATION "$inv")" || return 1
  [ "$(jget "$T/acc" answer)" = done ] || { WHY="people.accept on A did not answer done: $(first "$T/acc")"; return 1; }
  ask "grant.give_role of member to the seat on A" "$T/role" oa call grant.give_role "$(fill "$M2_ROLE" PERSON "$SEAT")" || return 1
  [ "$(jget "$T/role" answer)" = done ] || { WHY="grant.give_role of member to the seat on A did not answer done: $(first "$T/role")"; return 1; }
  local m; for m in "$A_MACHINE" "$B_MACHINE"; do
    ask "machine.name_agent of the seat for machine ${m:0:12} on A" "$T/named.$m" oa call machine.name_agent "$(fill "$M2_NAME_AGENT" PERSON "$SEAT" MACHINE "$m")" || return 1
    [ "$(jget "$T/named.$m" answer)" = done ] || { WHY="machine.name_agent of the seat for machine ${m:0:12} on A did not answer done: $(first "$T/named.$m")"; return 1; }
  done
  ask "scope.add_to_room of the seat on A" "$T/added" oa call scope.add_to_room --place "$PLACE" "$(fill "$M2_ROOM_ADD" ROOM "$ROOM" PERSON "$SEAT")" || return 1
  [ "$(jget "$T/added" answer)" = done ] || { WHY="scope.add_to_room of the seat on A did not answer done: $(first "$T/added")"; return 1; }
  KA=$T/seat
  ask "\`key new <folder> --person <seat>\` on A" "$T/key" oa key new "$KA" --person "$SEAT" || return 1
  local enrol; enrol=$(jget "$T/key" args_raw) || { WHY="\`key new --person\` on A printed no args_raw: $(first "$T/key")"; return 1; }
  local call; call="m2-turn-on-b-enrol-$(basename "$T")"
  oa call people.enrol_key --call "$call" --args-raw "$enrol" > "$T/a.enrol" 2> "$T/a.enrol.err" \
    || { WHY="people.enrol_key of the seat's key on A was refused: $(first "$T/a.enrol.err" "$T/a.enrol")"; return 1; }
  case "$(jget "$T/a.enrol" answer)" in
    done) ;;
    held) owners_confirm "$call" "$enrol" || return 1 ;;
    *) WHY="people.enrol_key of the seat's key on A answered neither done nor held: $(first "$T/a.enrol")"; return 1 ;;
  esac
  KB=$TB/seat
  if [ -n "$M1_HOST_B" ]; then
    scp -q -r -o BatchMode=yes "$KA" "$M1_HOST_B:$KB" 2> "$T/kb.err" || { WHY="the seat's key folder does not copy to B: $(first "$T/kb.err")"; return 1; }
  else cp -a "$KA" "$KB"; fi
  passed "the seat ${SEAT:0:12}: let in, the role member, both machines named, in the room, its key enrolled and its key folder on B"
}

# until_on <side> <out> <secs> <test...>: read the room as the seat on that host until the test holds of the page, at most secs
until_on() {
  local side=$1 out=$2 secs=$3 s0; shift 3; s0=$(date +%s)
  while :; do
    room_on "$side" "$out"
    "$@" "$out" && return 0
    [ $(( $(date +%s) - s0 )) -lt "$secs" ] || return 1
    sleep 2
  done
}
holds_turn() { [ -n "$(field "$2" "$1" 1)" ]; }
holds_complete() { [ "$(field "$2" "$1" 3)" = Complete ]; }

K1=""; A_HEAD=""; B_TURN=""; A_TURN=""
turn_on_b() {
  build || return 1
  need_a && need_pack notes && need_pack talk && need_b || return 1
  own_key_only a && own_key_only b || return 1
  ask "scope.make_room on A" "$T/rm" oa call scope.make_room --place "$PLACE" "$M1_MAKE_ROOM" || return 1
  ROOM=$(room_made "$T/rm") || { WHY="scope.make_room on A did not answer done with a room: $(first "$T/rm")"; return 1; }
  local k
  for k in plan decision result; do
    ask "notes.kind.register of the kind $k on A" "$T/kind.$k" oa call notes.kind.register --place "$PLACE" "$(fill "$M2_KIND" KIND "$k" NAME "${k^}")" || return 1
    [ "$(jget "$T/kind.$k" answer)" = done ] || { WHY="notes.kind.register of the kind $k did not answer done: $(first "$T/kind.$k")"; return 1; }
  done
  make_seat || return 1
  # on A: a kept turn, then an open turn, A's head
  hook_on a start "$T/a.start1" "turn 1: $QUERY"; clean "$T/a.start1" "hook start of the first turn on A" || return 1
  hook_on a end "$T/a.end1" "turn 1: $QUERY" "read the order on A"; clean "$T/a.end1" "hook end of the first turn on A" || return 1
  K1=$(kept_turn "$T/a.end1"); [ -n "$K1" ] || { WHY="hook end of the first turn on A kept no turn: $(first "$T/a.end1")"; return 1; }
  hook_on a start "$T/a.start2" "turn 2: $QUERY"; clean "$T/a.start2" "hook start of the second turn on A" || return 1
  room_on a "$T/a.room1"
  A_HEAD=$(head_of "$T/a.room1")
  [ "$(ids_of "$T/a.room1")" = "$K1 $A_HEAD" ] && [ "$(field "$T/a.room1" "$A_HEAD" 3)" = Incomplete ] && [ "$(field "$T/a.room1" "$A_HEAD" 2)" = "$K1" ] \
    || { WHY="on A the room does not read the kept turn $K1 and then an open turn after it as the head: $(turns_of "$T/a.room1" | tr '\n' ';' | head -c 400) $(first "$T/a.room1.err")"; return 1; }
  passed "on A as the seat: the kept turn ${K1:0:12}, then the open turn ${A_HEAD:0:12}, A's head"
  # on B, once B holds A's open turn: the start opens the seat's turn after A's head
  until_on b "$T/b.room0" 90 holds_turn "$A_HEAD" || { WHY="B did not hold A's open turn $A_HEAD within 90 s: $(turns_of "$T/b.room0" | tr '\n' ';' | head -c 300) $(first "$T/b.room0.err" "$T/b.room0")"; return 1; }
  hook_on b start "$T/b.start" "turn 3: $QUERY"; clean "$T/b.start" "hook start on B" || return 1
  room_on b "$T/b.room1"
  B_TURN=$(head_of "$T/b.room1")
  [ -n "$B_TURN" ] && [ "$B_TURN" != none ] && [ "$B_TURN" != "$A_HEAD" ] && [ "$(field "$T/b.room1" "$B_TURN" 4)" = "$SEAT" ] && [ "$(field "$T/b.room1" "$B_TURN" 3)" = Incomplete ] \
    || { WHY="after hook start on B, B's head is not an open turn of the seat: $(turns_of "$T/b.room1" | tr '\n' ';' | head -c 400) $(first "$T/b.room1.err")"; return 1; }
  [ "$(field "$T/b.room1" "$B_TURN" 2)" = "$A_HEAD" ] || { WHY="B's turn $B_TURN follows $(field "$T/b.room1" "$B_TURN" 2), not A's head $A_HEAD"; return 1; }
  passed "hook start on B exited 0 with nothing on its standard error; its turn ${B_TURN:0:12} follows A's head ${A_HEAD:0:12}"
  hook_on b end "$T/b.end" "turn 3: $QUERY" "went on with the vertical scans on B"; clean "$T/b.end" "hook end on B" || return 1
  [ "$(kept_turn "$T/b.end")" = "$B_TURN" ] || { WHY="hook end on B kept $(kept_turn "$T/b.end"), not B's turn $B_TURN: $(first "$T/b.end")"; return 1; }
  passed "hook end on B kept the turn ${B_TURN:0:12}"
  # on A: the turns in that order, then a turn on A after B's
  until_on a "$T/a.room2" 90 holds_complete "$B_TURN" || { WHY="A did not hold B's kept turn $B_TURN within 90 s: $(turns_of "$T/a.room2" | tr '\n' ';' | head -c 300) $(first "$T/a.room2.err" "$T/a.room2")"; return 1; }
  [ "$(ids_of "$T/a.room2")" = "$K1 $A_HEAD $B_TURN" ] || { WHY="A reads the turns $(ids_of "$T/a.room2"), not $K1 $A_HEAD $B_TURN in that order"; return 1; }
  passed "A reads the turns ${K1:0:12}, ${A_HEAD:0:12}, ${B_TURN:0:12} in that order"
  hook_on a start "$T/a.start3" "turn 4: $QUERY"; clean "$T/a.start3" "hook start of the turn on A after B's" || return 1
  room_on a "$T/a.room3"
  A_TURN=$(head_of "$T/a.room3")
  [ "$(ids_of "$T/a.room3")" = "$K1 $A_HEAD $B_TURN $A_TURN" ] && [ "$(field "$T/a.room3" "$A_TURN" 4)" = "$SEAT" ] \
    || { WHY="after hook start on A, A's head is not a new turn of the seat after B's: $(turns_of "$T/a.room3" | tr '\n' ';' | head -c 400) $(first "$T/a.room3.err")"; return 1; }
  [ "$(field "$T/a.room3" "$A_TURN" 2)" = "$B_TURN" ] || { WHY="the turn $A_TURN on A follows $(field "$T/a.room3" "$A_TURN" 2), not B's turn $B_TURN"; return 1; }
  hook_on a end "$T/a.end3" "turn 4: $QUERY" "went on after B on A"; clean "$T/a.end3" "hook end of the turn on A after B's" || return 1
  [ "$(kept_turn "$T/a.end3")" = "$A_TURN" ] || { WHY="hook end on A kept $(kept_turn "$T/a.end3"), not A's turn $A_TURN: $(first "$T/a.end3")"; return 1; }
  passed "a turn on A, ${A_TURN:0:12}, follows B's turn ${B_TURN:0:12} and hook end on A kept it"
  if [ -z "$M1_HOST_B" ]; then
    WHY="the turns held on two hosts ON THIS MACHINE; no second machine: M1_HOST_B is not set (nor in $M1_CONF_FILE)"; return 1
  fi
}

WHY=""
if turn_on_b; then
  echo "turn_on_b: green (as a seat through the keyed door with the hook lines as attach.sh prints them: on A the kept turn ${K1:0:12} and the open turn ${A_HEAD:0:12}; on B $M1_HOST_B hook start exited 0 with no refusal and its turn ${B_TURN:0:12} follows A's head; hook end on B kept it; A read the three in that order; the turn ${A_TURN:0:12} on A follows B's)"; exit 0
else echo "turn_on_b: red (${WHY:-no answer})"; exit 1; fi
