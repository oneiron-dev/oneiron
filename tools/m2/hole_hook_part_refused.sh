#!/usr/bin/env bash
# hole_hook_part_refused.sh: A HOOK GIVES THE PARTS IT COULD READ WHEN ONE READ IS REFUSED (row hole-hook-part-refused;
# ja-ocr's hole of 7 Dec 15:45 to 16:28: talk.read.room was refused gate.not_available_here, talk being in force under
# another declaration than the one the program links, and the WHOLE start hook and end hook failed). Host A is the
# machine it runs on; it needs no second host. Its OWN vault on A (tools/m1/lib.sh), the host started with the seats'
# side of its door (tools/m2/seat.sh); no unit, no ssh, the trial vault untouched:
#   1. a seat (an agent with its own key, the role member, in the room) writes a note of kind plan and one of kind
#      decision at a place; the room holds one turn of talk with a word of its own;
#   2. REFUSED: A runs the example oneiron_talk_unraised of hosts/home (this tree's program, talk's declaration changed
#      under its version: the state the trial vault was in), so talk.read.room is refused gate.not_available_here.
#      `hook start` and `hook end` of the seat each exit 0; the FIRST line each prints names talk.read.room and the
#      code gate.not_available_here; the start prints the seat's plan and decision and no turn of the room, and says
#      nothing on its standard error (a loop that reads a line there as a failed hook keeps the recall);
#   3. THE REFUSAL GONE: A runs this tree's program again; the same `hook start` prints the room's turn and no such line,
#      and the same `hook end` keeps the turn and prints no such line.
# With no M1_PROGRAM and M2_UNRAISED_PROGRAM the two programs of this tree are built:
#   cargo build -p host-node && cargo build -p host-home --bin oneiron --example oneiron_talk_unraised
# One line: "hole_hook_part_refused: green (...)" or "hole_hook_part_refused: red (<the first answer not expected>)";
# lines "passed: ..." come before it. --keep leaves the host's folder. Exit 0 green, 1 red, 2 usage.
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
M1_PROGRAM=${M1_PROGRAM:-}; UNRAISED=${M2_UNRAISED_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
case "$UNRAISED" in ""|/*) ;; *) UNRAISED=$PWD/$UNRAISED ;; esac
T=$(mktemp -d /tmp/m2-hook-part-refused.XXXXXX)
trap m1_cleanup EXIT
WHY=""; SAID=""
CODE=gate.not_available_here

build() {
  [ -n "$M1_PROGRAM" ] && [ -n "$UNRAISED" ] && return 0
  local target=${CARGO_TARGET_DIR:-$ROOT/target}
  ( cd "$ROOT" && PATH=$HOME/.cargo/bin:$PATH && cargo build -q -p host-node && cargo build -q -p host-home --bin oneiron --example oneiron_talk_unraised ) > "$T/build.log" 2>&1 \
    || { WHY="the programs of this tree do not build: $(grep -m1 -E '^error' "$T/build.log" | cut -c1-200)"; return 1; }
  M1_PROGRAM=${M1_PROGRAM:-$target/debug/oneiron}; UNRAISED=${UNRAISED:-$target/debug/examples/oneiron_talk_unraised}
  [ -x "$M1_PROGRAM" ] && [ -x "$UNRAISED" ] || { WHY="the build left no program $M1_PROGRAM or $UNRAISED"; return 1; }
}

# ---- the seat and its one key, made by the Owner (as tools/m2/hook_start_race.sh makes them)
M2_INVITE='{"kind":"Agent","label":"lead","lasts":86400000,"by_link":false,"asks_account":false}'
M2_ACCEPT='{"invitation":"@INVITATION@"}'
M2_ROLE='{"holder":{"kind":"Person","id":"@PERSON@"},"role":"member","reach":"Vault"}'
M2_NAME_AGENT='{"agent":"@PERSON@","machine":"@MACHINE@","moved_from":null}'
M2_ADD='{"room":"@ROOM@","who":"@PERSON@","history":"Full","role":null}'
# a note of the seat's own: an agent writes content it observed (memory.source_not_the_writers)
M2_NOTE='{"kind":"@KIND@","title":"@TITLE@","text":"@TEXT@","tags":[],"about":[],"overrides":{"extraction":null,"level":null,"retention":null,"archive_after_days":null},"source":"Observed","written_from":[],"origin":null}'
M2_KIND='{"kind":"@KIND@","name":"@NAME@","extraction":"allowed","level":"vault","retention":"durable","archive_after_days":null}'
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
  local call; call="m2-hook-part-refused-enrol-$(basename "$T")"
  oa call people.enrol_key --call "$call" --args-raw "$enrol" > "$T/a.enrol" 2> "$T/a.enrol.err" \
    || { WHY="people.enrol_key of the person's key was refused: $(first "$T/a.enrol.err" "$T/a.enrol")"; return 1; }
  case "$(jget "$T/a.enrol" answer)" in
    done) ;;
    held) owners_confirm "$call" "$enrol" || return 1 ;;
    *) WHY="people.enrol_key of the person's key answered neither done nor held: $(first "$T/a.enrol")"; return 1 ;;
  esac
}

# as_lead <args...>: the program A runs now, in a session that holds only the seat's key folder and the seats' side
as_lead() { ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_REPLY_VIEW=whole ONEIRON_DOOR="$T/a.seat" timeout "${M1_CALL_SECS:-60}" "$M1_PROGRAM" --as "$KA" "$@" ); }
# hook <start|end> <tag> [stdin]: the seat's hook in the room; $T/<tag>.out, $T/<tag>.err, RC
RC=0
hook() {
  local word=$1 tag=$2 input=${3:-}
  if [ "$word" = start ]; then as_lead hook start --place "$RP" --room "$RR" --query "$ASKED" > "$T/$tag.out" 2> "$T/$tag.err" < /dev/null
  else printf '%s' "$input" | as_lead hook end --place "$RP" --room "$RR" > "$T/$tag.out" 2> "$T/$tag.err"; fi
  RC=$?
}
# restart_on <program>: A stopped and run again on that program (the same data and keys, the seats' side)
restart_on() {
  stop_a; M1_PROGRAM=$1
  start_a || return 1
}

RP=""; RR=""; PLAN=""; DECISION=""; TALK=""
ASKED=""
check() {
  build || return 1
  local base=$M1_PROGRAM
  need_a && need_pack notes && need_pack talk || return 1
  make_person || return 1
  ask "\`id\` on A (the seat's place)" "$T/place" oa id || return 1
  RP=$(head -1 "$T/place"); [ -n "$RP" ] || { WHY="\`id\` on A drew no place"; return 1; }
  local k
  for k in plan decision; do
    ask "notes.kind.register of $k" "$T/kind.$k" oa call notes.kind.register --place "$RP" "$(fill "$M2_KIND" KIND "$k" NAME "$k")" || return 1
  done
  ask "scope.make_room at the seat's place" "$T/rm" oa call scope.make_room --place "$RP" "$M1_MAKE_ROOM" || return 1
  RR=$(room_made "$T/rm") || { WHY="scope.make_room did not answer done with a room: $(first "$T/rm")"; return 1; }
  ask "scope.add_to_room of the seat" "$T/add" oa call scope.add_to_room --place "$RP" "$(fill "$M2_ADD" ROOM "$RR" PERSON "$LEAD")" || return 1
  local word="medlar$RANDOM$$"
  ASKED="where do the $word pages go"
  ask "the seat's notes.create of its plan" "$T/plan" as_lead call notes.create --place "$RP" "$(fill "$M2_NOTE" KIND plan TITLE "Plan of the order" TEXT "scan the vertical pages of the order first")" || return 1
  PLAN=$(unwrap < "$T/plan" | python3 -I -c 'import json, sys; print(json.load(sys.stdin)["note"])' 2>/dev/null) || { WHY="the plan's notes.create answered no note: $(first "$T/plan")"; return 1; }
  ask "the seat's notes.create of its decision" "$T/dec" as_lead call notes.create --place "$RP" "$(fill "$M2_NOTE" KIND decision TITLE "Decision on the ruby" TEXT "the ruby text is kept beside its base")" || return 1
  DECISION=$(unwrap < "$T/dec" | python3 -I -c 'import json, sys; print(json.load(sys.stdin)["note"])' 2>/dev/null) || { WHY="the decision's notes.create answered no note: $(first "$T/dec")"; return 1; }
  hook end talk "the $word pages go to the north shelf, by the quince hedge"
  [ "$RC" = 0 ] && grep -q '^kept turn ' "$T/talk.out" || { WHY="the room's turn of talk was not kept (exit $RC): $(first "$T/talk.err" "$T/talk.out")"; return 1; }
  TALK=$(sed -n 's/^kept turn \([^ ]*\) in room.*/\1/p' "$T/talk.out" | head -1)
  passed "a seat (${LEAD:0:12}, its own key) wrote its plan ${PLAN:0:12} and decision ${DECISION:0:12}; the room holds the turn ${TALK:0:12} with the word $word"

  # ---- 2. refused: talk in force under another declaration than the one the program links
  restart_on "$UNRAISED" || return 1
  as_lead call talk.read.room --place "$RP" "{\"room\":\"$RR\",\"after\":null,\"rows\":null}" > "$T/sim.read" 2> "$T/sim.read.err" \
    && { WHY="on the program whose talk declaration differs, talk.read.room was not refused: $(first "$T/sim.read")"; return 1; }
  grep -q "$CODE" "$T/sim.read.err" "$T/sim.read" || { WHY="talk.read.room was refused otherwise than $CODE: $(first "$T/sim.read.err" "$T/sim.read")"; return 1; }
  hook start s1
  [ "$RC" = 0 ] || { WHY="refused, hook start gave exit $RC: $(first "$T/s1.err" "$T/s1.out")"; return 1; }
  local top; top=$(head -1 "$T/s1.out")
  [[ "$top" == *talk.read.room*"$CODE"* ]] || { WHY="refused, hook start's first line does not name talk.read.room and $CODE: \"$top\" (stderr: $(first "$T/s1.err"))"; return 1; }
  [ "$(grep -c "$CODE" "$T/s1.out")" = 1 ] || { WHY="refused, hook start names the refusal on more than one line: $(first "$T/s1.out")"; return 1; }
  grep -q "$PLAN" "$T/s1.out" && grep -q "$DECISION" "$T/s1.out" || { WHY="refused, hook start does not hold the seat's plan and decision: $(first "$T/s1.out")"; return 1; }
  grep -q "^- turn " "$T/s1.out" && { WHY="refused, hook start printed a turn of the room: $(first "$T/s1.out")"; return 1; }
  [ -s "$T/s1.err" ] && { WHY="refused, hook start said on its standard error (a loop reads that as a failed hook and drops the recall): $(first "$T/s1.err")"; return 1; }
  passed "refused (talk.read.room: $CODE): hook start exit 0, its first line \"${top:0:160}\", the plan and the decision below it, no turn of the room, nothing on its standard error"
  hook end e1 "asked: $ASKED
done and said: they go north"
  [ "$RC" = 0 ] || { WHY="refused, hook end gave exit $RC: $(first "$T/e1.err" "$T/e1.out")"; return 1; }
  top=$(head -1 "$T/e1.out")
  [[ "$top" == *talk.read.room*"$CODE"* ]] || { WHY="refused, hook end's first line does not name talk.read.room and $CODE: \"$top\" (stderr: $(first "$T/e1.err"))"; return 1; }
  [ "$(grep -c "$CODE" "$T/e1.out")" = 1 ] || { WHY="refused, hook end names the refusal on more than one line: $(first "$T/e1.out")"; return 1; }
  passed "refused: hook end exit 0, its first line \"${top:0:160}\"; then: $(sed -n 2p "$T/e1.out" | cut -c1-120)$(first "$T/e1.err" | cut -c1-200)"

  # ---- 3. the refusal gone: the program that links talk's declaration in force
  restart_on "$base" || return 1
  hook start s2
  [ "$RC" = 0 ] || { WHY="with the refusal gone, hook start gave exit $RC: $(first "$T/s2.err" "$T/s2.out")"; return 1; }
  grep -q "talk.read.room\|$CODE" "$T/s2.out" && { WHY="with the refusal gone, hook start still names a refusal: $(first "$T/s2.out")"; return 1; }
  grep -q "^- turn $TALK in room " "$T/s2.out" || { WHY="with the refusal gone, hook start does not print the room's turn $TALK: $(first "$T/s2.out" "$T/s2.err")"; return 1; }
  grep -q "$PLAN" "$T/s2.out" && grep -q "$DECISION" "$T/s2.out" || { WHY="with the refusal gone, hook start does not hold the plan and decision: $(first "$T/s2.out")"; return 1; }
  hook end e2 "asked: $ASKED
done and said: they go north"
  [ "$RC" = 0 ] && grep -q '^kept turn ' "$T/e2.out" || { WHY="with the refusal gone, hook end kept no turn (exit $RC): $(first "$T/e2.err" "$T/e2.out")"; return 1; }
  grep -q "talk.read.room\|$CODE" "$T/e2.out" && { WHY="with the refusal gone, hook end still names a refusal: $(first "$T/e2.out")"; return 1; }
  passed "the refusal gone: hook start prints the room's turn $TALK and no such line; hook end: $(head -1 "$T/e2.out")"
  SAID="talk.read.room refused $CODE: hook start and end exit 0 and name it in their first line, the start holds the plan and decision; with it gone, the room's turn is printed and the end keeps its turn"
}

if check; then echo "hole_hook_part_refused: green ($SAID)"; exit 0
else echo "hole_hook_part_refused: red (${WHY:-no answer})"; exit 1; fi
