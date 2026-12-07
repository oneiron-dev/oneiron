#!/usr/bin/env bash
# step1.sh: M2 STEP 1, "a builder has a key of its own and speaks at the door as itself" (row m2-builder-key), on two of our
# machines. Host A is the machine it runs on; host B is reached by ssh at M1_HOST_B (unset: a second host on this machine, and
# the step stays red), as in tools/m1.
#   M1_PROGRAM=<oneiron> [M1_HOST_B=<ssh name>] bash tools/m2/step1.sh [--keep]
# The Owner makes the vault on A and joins B (tools/m1/lib.sh, as M1's step 2), writes the lane's page as a note, and makes a
# builder: an agent (people.invite of kind Agent, people.accept), the role member at the vault (grant.give_role: read and
# write notes, the work of a member), both machines named for it (machine.name_agent: an agent's Grant counts on a machine
# named for it, GR-8), and a key of its own (`key new <folder> --person <builder>`, enrolled by the Owner with
# people.enrol_key; a hold of it takes his one confirm, as in M1). The builder's key folder is copied to B. Then a session that
# holds only that folder and the path of the seats' side of the door (tools/m2/seat.sh), on A and on B, is answered as the
# builder (the receipt's actor), finds the Owner's page note (its writer the Owner), and writes a note whose writer is the
# builder, found on the other machine. One line: "step 1 green: ..." or "step 1 red: <the first answer not expected>"; lines
# "passed: ..." (the Owner's confirms) come before it. --keep leaves both hosts' folders. Exit 0 green, 1 red, 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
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
T=$(mktemp -d /tmp/m2-step1.XXXXXX)
trap m1_cleanup EXIT

NAME=${M2_BUILDER_NAME:-wren}
PAGE_TEXT="the lane page of the engine: take the next row, build it until its done command prints its line, test, hand it in"
M2_INVITE='{"kind":"Agent","label":"@NAME@","lasts":86400000,"by_link":false,"asks_account":false}'
M2_ACCEPT='{"invitation":"@INVITATION@"}'
M2_ROLE='{"holder":{"kind":"Person","id":"@PERSON@"},"role":"member","reach":"Vault"}'
M2_FIND='{"words":"@WORDS@","kind":null,"count":null}'
# an agent's note is what it observed: "only a human states" (ARCH-0040, memory.source_not_the_writers)
M2_NOTE=${M1_NOTE/UserStated/Observed}
M2_NAME_AGENT='{"agent":"@PERSON@","machine":"@MACHINE@","moved_from":null}'
BUILDER=""; KA=""; KB=""

# as_a / as_b <args...>: the program, in a session that holds only the builder's key folder and the path of the seats' side
# of the door, where a call is proved by the caller's own key alone (tools/m2/seat.sh)
as_a() { ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$T/a.seat" timeout "${M1_CALL_SECS:-60}" "$M1_PROGRAM" --as "$KA" "$@" ); }
as_b() {
  local q; q=$(printf '%q ' "$@")
  on_b "cd $TB && env -i PATH=/usr/bin:/bin ONEIRON_DOOR=$TB/b.seat timeout ${M1_CALL_SECS:-60} $TB/o --as $KB $q"
}
# actor <file>: the id of the person the printed answer's receipt names as its actor
actor() { python3 -I -c '
import json, sys
a = json.load(open(sys.argv[1]))["receipt"]["actor"]
if a.get("kind") != "Person": sys.exit(1)
print(a["id"])' "$1" 2>/dev/null; }
# writer_of <file> <note id>: the writer notes.find printed for that note
writer_of() { python3 -I -c '
import json, sys
d = json.load(open(sys.argv[1])); d = d["output"] if isinstance(d, dict) and "output" in d else d
w = [f["note"]["writer"] for f in d if f["note"]["note"] == sys.argv[2]]
if len(w) != 1: sys.exit(1)
print(w[0])' "$1" "$2" 2>/dev/null; }
strip() { local s=${1#\"}; printf '%s' "${s%\"}"; }

# make_builder: the Owner's acts at A's door: the agent invited and let in, its role, its key made and enrolled
make_builder() {
  ask "people.invite of an agent on A" "$T/inv" oa call people.invite "$(fill "$M2_INVITE" NAME "$NAME")" || return 1
  local inv; inv=$(unwrap < "$T/inv" > "$T/inv.json" && jget "$T/inv.json" invitation) || { WHY="people.invite on A answered no invitation: $(first "$T/inv")"; return 1; }
  BUILDER=$(jget "$T/inv.json" person) || { WHY="people.invite on A answered no person: $(first "$T/inv")"; return 1; }
  ask "people.accept of the agent's invitation on A" "$T/acc" oa call people.accept "$(fill "$M2_ACCEPT" INVITATION "$inv")" || return 1
  [ "$(jget "$T/acc" answer)" = done ] && [ "$(unwrap < "$T/acc" | tr -d '"')" = "$BUILDER" ] \
    || { WHY="people.accept on A did not answer done with the person $BUILDER: $(first "$T/acc")"; return 1; }
  ask "people.read on A" "$T/who" oa call people.read null || return 1
  ask "grant.give_role of member to the builder on A" "$T/role" oa call grant.give_role "$(fill "$M2_ROLE" PERSON "$BUILDER")" || return 1
  [ "$(jget "$T/role" answer)" = done ] || { WHY="grant.give_role of member to the builder on A did not answer done: $(first "$T/role")"; return 1; }
  # GR-8 (ARCH-0093 1.6): an agent's Grant counts on a machine named for it; elsewhere its writes wait. The Owner names
  # both machines for the builder (machine.name_agent, his own act).
  local m; for m in "$A_MACHINE" "$B_MACHINE"; do
    ask "machine.name_agent of the builder for machine ${m:0:12} on A" "$T/named.$m" oa call machine.name_agent "$(fill "$M2_NAME_AGENT" PERSON "$BUILDER" MACHINE "$m")" || return 1
    [ "$(jget "$T/named.$m" answer)" = done ] || { WHY="machine.name_agent of the builder for machine ${m:0:12} on A did not answer done: $(first "$T/named.$m")"; return 1; }
  done
  KA=$T/builder
  ask "\`key new <folder> --person <builder>\` on A" "$T/key" oa key new "$KA" --person "$BUILDER" || return 1
  local enrol; enrol=$(jget "$T/key" args_raw) || { WHY="\`key new --person\` on A printed no args_raw: $(first "$T/key")"; return 1; }
  local call; call="m2-builder-enrol-$(basename "$T")"
  oa call people.enrol_key --call "$call" --args-raw "$enrol" > "$T/a.enrol" 2> "$T/a.enrol.err" \
    || { WHY="people.enrol_key of the builder's key on A was refused: $(first "$T/a.enrol.err" "$T/a.enrol")"; return 1; }
  case "$(jget "$T/a.enrol" answer)" in
    done) passed "people.enrol_key of the builder's key on A answered done at once" ;;
    held) owners_confirm "$call" "$enrol" || return 1 ;;
    *) WHY="people.enrol_key of the builder's key on A answered neither done nor held: $(first "$T/a.enrol")"; return 1 ;;
  esac
  # the key folder goes to B as it is: the builder's session there holds it and the door's path, nothing else
  if [ -n "$M1_HOST_B" ]; then
    KB=$TB/builder
    scp -q -r -o BatchMode=yes "$KA" "$M1_HOST_B:$KB" 2> "$T/kb.err" || { WHY="the builder's key folder does not copy to B: $(first "$T/kb.err")"; return 1; }
  else
    KB=$TB/builder; cp -a "$KA" "$KB"
  fi
}

# speaks <a|b> <secs>: people.read as the builder on that machine is answered, its receipt's actor the builder (on B, once the
# enrolment has travelled there: refused people.key_not_bound until then)
speaks() {
  local side=$1 secs=$2 out=$T/$1.speaks t0; t0=$(date +%s)
  while :; do
    if [ "$side" = a ]; then M1_CALL_SECS=10 as_a call people.read null > "$out" 2> "$out.err" && break
    else M1_CALL_SECS=10 as_b call people.read null > "$out" 2> "$out.err" && break; fi
    grep -q 'people.key_not_bound' "$out.err" "$out" && [ $(( $(date +%s) - t0 )) -lt "$secs" ] \
      || { WHY="people.read on ${side^^} with the builder's key file alone was refused: $(first "$out.err" "$out")"; return 1; }
    sleep 0.5
  done
  local who; who=$(actor "$out")
  [ "$who" = "$BUILDER" ] || { WHY="people.read on ${side^^} with the builder's key file alone was answered as ${who:-nobody}, not the builder $BUILDER: $(first "$out")"; return 1; }
}
# finds <a|b> <word> <note id> <writer> <secs>: notes.find as the builder on that machine finds the note, written by that writer
finds() {
  local side=$1 word=$2 note=$3 want=$4 secs=$5 out=$T/$1.find.$2 i w=""
  for i in $(seq 1 "$secs"); do
    if [ "$side" = a ]; then as_a call notes.find --place "$PLACE" "$(fill "$M2_FIND" WORDS "$word")" > "$out" 2> "$out.err"
    else as_b call notes.find --place "$PLACE" "$(fill "$M2_FIND" WORDS "$word")" > "$out" 2> "$out.err"; fi
    w=$(writer_of "$out" "$note") && break
    sleep 1
  done
  [ -n "$w" ] || { WHY="notes.find on ${side^^} as the builder does not find the note $note in $secs s: $(first "$out.err" "$out")"; return 1; }
  [ "$w" = "$want" ] || { WHY="notes.find on ${side^^} as the builder gives the note $note with the writer $w, not $want"; return 1; }
}
# writes <a|b> <title> <text>: notes.create as the builder on that machine; NOTE is the note's id, its receipt's actor the builder
writes() {
  local side=$1 out=$T/$1.bnc who
  if [ "$side" = a ]; then as_a call notes.create --place "$PLACE" "$(fill "$M2_NOTE" TITLE "$2" TEXT "$3")" > "$out" 2> "$out.err"
  else as_b call notes.create --place "$PLACE" "$(fill "$M2_NOTE" TITLE "$2" TEXT "$3")" > "$out" 2> "$out.err"; fi \
    || { WHY="notes.create on ${side^^} as the builder was refused: $(first "$out.err" "$out")"; return 1; }
  NOTE=$(unwrap < "$out" > "$out.json" && jget "$out.json" note) || { WHY="notes.create on ${side^^} as the builder answered no note: $(first "$out")"; return 1; }
  who=$(actor "$out")
  [ "$who" = "$BUILDER" ] || { WHY="notes.create on ${side^^} with the builder's key was written as ${who:-nobody}, not the builder $BUILDER"; return 1; }
}

step1() {
  need_a && need_pack notes && need_b || return 1
  a_note "The lane page" "$PAGE_TEXT" || return 1; local page; page=$(strip "$NOTE")
  make_builder || return 1
  speaks a 30 || return 1
  speaks b 60 || return 1
  own_key_only a && own_key_only b || return 1
  passed "the door the builder is handed, on A and on B, carries no call that names no key (host.door_not_the_owners_side)"
  finds a lane "$page" "$OWNER" 90 || return 1
  finds b lane "$page" "$OWNER" 90 || return 1
  writes b "From the builder on B" "the builder wrote this walnut note on the second machine" || return 1; local nb; nb=$(strip "$NOTE")
  finds a walnut "$nb" "$BUILDER" 90 || return 1
  writes a "From the builder on A" "the builder wrote this hazel note on the first machine" || return 1; local na; na=$(strip "$NOTE")
  finds b hazel "$na" "$BUILDER" 90 || return 1
  if [ -z "$M1_HOST_B" ]; then
    WHY="the builder spoke as itself on two hosts ON THIS MACHINE; no second machine: M1_HOST_B is not set (nor in $M1_CONF_FILE)"; return 1
  fi
  WHY="the Owner made builder $NAME; with the builder's key file alone the door on A and the door on B answered as $NAME; the Owner's page note was read, and the builder's note names $NAME as its writer and was read on the other machine (person ${BUILDER:0:12}, an agent with the role member at the vault, named for both machines; B is $M1_HOST_B; notes ${nb:0:12} written on B and found on A, ${na:0:12} written on A and found on B)"
}

WHY=""
if step1; then echo "step 1 green: $WHY"; exit 0; else echo "step 1 red: ${WHY:-no answer}"; exit 1; fi
