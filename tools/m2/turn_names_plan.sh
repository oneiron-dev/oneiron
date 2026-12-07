#!/usr/bin/env bash
# turn_names_plan.sh: A TURN THAT REVISES THE PLAN IN PLACE NAMES THAT PLAN IN ITS WRITE RECORD (row turn-names-plan; M2-14
# of the batch read of M2: a turn that only edited an existing plan ended Complete with no `wrote: plan ...`, for the end
# hook counted a note by its row's first writer and moment, and an edit in place does not stamp that row again). On ONE
# machine: host A, the machine it runs on.
#   [M1_PROGRAM=<oneiron>] bash tools/m2/turn_names_plan.sh [--keep]
# With no M1_PROGRAM, the program of this tree is built as tools/m2/recall_plan.sh builds it. Its own vault on A, started
# with the seats' side of the door (tools/m2/seat.sh), the packs notes and talk installed (tools/m1/lib.sh); it touches no
# trial vault and no vault of the lane. The Owner makes a room, registers the kind plan and makes a seat as ja-ocr's lead
# is made (an agent let in, the role member, its machine named, in the room, its key made and enrolled). The seat, through
# the keyed door, writes a plan BEFORE any turn. Turn 1, with the hook lines as tools/m2/attach.sh prints them: hook start,
# the seat revises that plan in place (memory.edit_document, a new pin, the new text read at it), hook end: the turn is
# Complete and its last message names `wrote: plan <the plan>`, and nothing else. Turn 2: hook start, the OWNER revises the
# seat's plan and the seat writes a new note, hook end: the turn names the seat's new note and not the plan another person
# revised. Then the booked check of the batch read, as written: tools/review/test_m2_builder.py
# Builder.test_turn_names_an_existing_plan_revised_inside_it, in a vault of its own. One line: "turn_names_plan: green
# (...)" or "turn_names_plan: red (<the first answer that was not the expected one>)"; lines "passed: ..." come before it.
# --keep leaves A's folders. Exit 0 green, 1 red, 2 usage.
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
M1_HOST_B=""
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
T=$(mktemp -d /tmp/m2-turn-names-plan.XXXXXX)
trap m1_cleanup EXIT

M2_INVITE='{"kind":"Agent","label":"lead","lasts":86400000,"by_link":false,"asks_account":false}'
M2_ACCEPT='{"invitation":"@INVITATION@"}'
M2_ROLE='{"holder":{"kind":"Person","id":"@PERSON@"},"role":"member","reach":"Vault"}'
M2_NAME_AGENT='{"agent":"@PERSON@","machine":"@MACHINE@","moved_from":null}'
M2_ROOM_ADD='{"room":"@ROOM@","who":"@PERSON@","history":"Full","role":null}'
M2_KIND='{"kind":"plan","name":"Plan","extraction":"allowed","level":"vault","retention":"durable","archive_after_days":null}'
M2_NOTE='{"kind":"plan","title":"@TITLE@","text":"@TEXT@","tags":[],"about":[],"overrides":{"extraction":null,"level":null,"retention":null,"archive_after_days":null},"source":"Observed","written_from":[],"origin":null}'
M2_EDIT='{"entity":"@NOTE@","offset":0,"remove":@REMOVE@,"insert":"@TEXT@","source":"Observed","written_from":[]}'
M2_READ_AT='{"document":{"entity":"@NOTE@","fork":null},"at":"@PIN@"}'
M2_READ_ROOM='{"room":"@ROOM@","after":null,"rows":50}'
FIRST_TEXT="scan the first ten pages of the batch"
REVISED="rescan"
OWNERS="the owner adds: "
SEAT=""; KA=""; ROOM=""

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

# as_a <args...>: the program as the seat, in a session that holds only its key folder and the path of the seats' side
as_a() { ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$T/a.seat" timeout "${M1_CALL_SECS:-60}" "$M1_PROGRAM" --as "$KA" "$@" ); }
# hooks <start|end> <task> [result]: a hook line as tools/m2/attach.sh prints it, with the hooks' four variables
hooks() {
  local four=(ONEIRON_DOOR="$T/a.seat" ONEIRON_AS="$KA" ONEIRON_PLACE="$PLACE" ONEIRON_ROOM="$ROOM")
  local TASK=$2 RESULT=${3:-}
  if [ "$1" = start ]; then
    ( cd "$T" && env -i PATH=/usr/bin:/bin "${four[@]}" timeout "${M1_CALL_SECS:-120}" "$M1_PROGRAM" hook start --query "$TASK" )
  else
    printf 'asked: %s\ndone and said: %s\n' "$TASK" "$RESULT" | ( cd "$T" && env -i PATH=/usr/bin:/bin "${four[@]}" timeout "${M1_CALL_SECS:-120}" "$M1_PROGRAM" hook end )
  fi
}
# out <file> <field>: a field of a done call's output (a string bare, anything else as JSON); nothing when not done
out() { python3 -I -c '
import json, sys
d = json.load(open(sys.argv[1]))
if d.get("answer") != "done": sys.exit(1)
v = (d.get("output") or {}).get(sys.argv[2])
print(v if isinstance(v, str) else json.dumps(v))' "$@" 2>/dev/null; }
# turn_said <file> <turn>: the end and the last message of that turn in a done talk.read.room, as "<end>\t<text>"
turn_said() { python3 -I -c '
import json, sys
d = json.load(open(sys.argv[1]))
if d.get("answer") != "done": sys.exit(1)
for t in (d.get("output") or {}).get("turns", []):
    if t.get("turn") == sys.argv[2]:
        m = t.get("messages") or [{}]
        print("%s\t%s" % (t.get("end"), " | ".join((m[-1].get("text") or "").splitlines()))); sys.exit(0)
sys.exit(1)' "$@" 2>/dev/null; }

make_seat() {
  ask "people.invite of an agent on A" "$T/inv" oa call people.invite "$M2_INVITE" || return 1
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
  local call; call="m2-turn-names-plan-enrol-$(basename "$T")"
  oa call people.enrol_key --call "$call" --args-raw "$enrol" > "$T/a.enrol" 2> "$T/a.enrol.err" \
    || { WHY="people.enrol_key of the seat's key on A was refused: $(first "$T/a.enrol.err" "$T/a.enrol")"; return 1; }
  case "$(jget "$T/a.enrol" answer)" in
    done) ;;
    held) owners_confirm "$call" "$enrol" || return 1 ;;
    *) WHY="people.enrol_key of the seat's key on A answered neither done nor held: $(first "$T/a.enrol")"; return 1 ;;
  esac
  passed "the seat ${SEAT:0:12} on A: let in, the role member, its machine named, in the room, its key enrolled"
}

# turn <n> <task> <said> <then...>: hook start, the command <then...>, hook end as attach.sh prints them; TURN, END and
# SAID: the turn kept, its end and its last message as the seat reads the room
turn() {
  local n=$1 task=$2 result=$3; shift 3
  hooks start "$task" > "$T/start.$n" 2> "$T/start.$n.err"
  grep -q . "$T/start.$n.err" && { WHY="hook start of turn $n said: $(first "$T/start.$n.err")"; return 1; }
  "$@" || return 1
  hooks end "$task" "$result" > "$T/end.$n" 2> "$T/end.$n.err"
  TURN=$(sed -n 's/^kept turn \([0-9a-f]*\) in room .*/\1/p' "$T/end.$n")
  [ -n "$TURN" ] || { WHY="hook end of turn $n kept no turn: $(first "$T/end.$n.err" "$T/end.$n")"; return 1; }
  ask "talk.read.room as the seat after turn $n" "$T/room.$n" as_a call talk.read.room --place "$PLACE" "$(fill "$M2_READ_ROOM" ROOM "$ROOM")" || return 1
  local line; line=$(turn_said "$T/room.$n" "$TURN") || { WHY="talk.read.room as the seat gives no turn $TURN: $(first "$T/room.$n")"; return 1; }
  END=${line%%$'\t'*}; SAID=${line#*$'\t'}
  [ "$END" = Complete ] || { WHY="turn $n ($TURN) ended $END, not Complete: $SAID"; return 1; }
}

# the seat's revision of its plan inside turn 1: a new pin, and the new text read at it
REV_PIN=""
seat_revises() {
  ask "memory.edit_document of the plan as the seat" "$T/edit" as_a call memory.edit_document --place "$PLACE" "$(fill "$M2_EDIT" NOTE "$PLAN" REMOVE 4 TEXT "$REVISED")" || return 1
  REV_PIN=$(out "$T/edit" pin)
  [ -n "$REV_PIN" ] && [ "$REV_PIN" != null ] && [ "$REV_PIN" != "$PIN" ] || { WHY="memory.edit_document of the plan answered no pin of its own (the first is $PIN): $(first "$T/edit")"; return 1; }
  ask "memory.read_document_at of the plan at its new pin as the seat" "$T/read" as_a call memory.read_document_at --place "$PLACE" "$(fill "$M2_READ_AT" NOTE "$PLAN" PIN "$REV_PIN")" || return 1
  [ "$(out "$T/read" text)" = "$REVISED${FIRST_TEXT:4}" ] || { WHY="the plan read at its new pin is not the revised text: $(first "$T/read")"; return 1; }
}
# inside turn 2: the Owner revises the seat's plan; the seat writes a new note of its own
owner_revises_seat_writes() {
  ask "memory.edit_document of the seat's plan by the Owner" "$T/oedit" oa call memory.edit_document --place "$PLACE" "$(fill "$M2_EDIT" NOTE "$PLAN" REMOVE 0 TEXT "$OWNERS")" || return 1
  [ "$(jget "$T/oedit" answer)" = done ] || { WHY="memory.edit_document of the seat's plan by the Owner did not answer done: $(first "$T/oedit")"; return 1; }
  ask "notes.create of a second plan as the seat" "$T/second" as_a call notes.create --place "$PLACE" "$(fill "$M2_NOTE" TITLE "The next plan" TEXT "read the next ten pages")" || return 1
  SECOND=$(out "$T/second" note) || { WHY="notes.create of a second plan as the seat did not answer done: $(first "$T/second")"; return 1; }
}

turn_names_plan() {
  build || return 1
  need_a && need_pack notes && need_pack talk || return 1
  own_key_only a || return 1
  ask "scope.make_room on A" "$T/rm" oa call scope.make_room --place "$PLACE" "$M1_MAKE_ROOM" || return 1
  ROOM=$(room_made "$T/rm") || { WHY="scope.make_room on A did not answer done with a room: $(first "$T/rm")"; return 1; }
  ask "notes.kind.register of the kind plan on A" "$T/kind" oa call notes.kind.register --place "$PLACE" "$M2_KIND" || return 1
  [ "$(jget "$T/kind" answer)" = done ] || { WHY="notes.kind.register of the kind plan did not answer done: $(first "$T/kind")"; return 1; }
  make_seat || return 1
  # the plan, written before any turn
  ask "notes.create of the plan as the seat" "$T/plan" as_a call notes.create --place "$PLACE" "$(fill "$M2_NOTE" TITLE "The plan" TEXT "$FIRST_TEXT")" || return 1
  PLAN=$(out "$T/plan" note) || { WHY="notes.create of the plan as the seat did not answer done: $(first "$T/plan")"; return 1; }
  PIN=$(out "$T/plan" pin)
  passed "the seat wrote the plan ${PLAN:0:12} (pin ${PIN:0:12}) before any turn"
  # turn 1: the seat revises the plan in place, and nothing else
  turn 1 "revise the sample" "revised" seat_revises || return 1
  case "$SAID" in
    *"wrote: plan $PLAN") ;;
    *) WHY="turn 1 ($TURN) revised the plan $PLAN in place (pin ${REV_PIN:0:12}) and its last message does not name it alone: $SAID"; return 1 ;;
  esac
  passed "turn 1 (${TURN:0:12}) revised the plan in place (pin ${REV_PIN:0:12}, its text read at it) and is Complete, its last message ending \"wrote: plan ${PLAN:0:12}...\""
  # turn 2: another person's revision of the seat's plan is not the seat's write; the seat's own new note is
  SECOND=""
  turn 2 "plan the next pages" "planned" owner_revises_seat_writes || return 1
  case "$SAID" in
    *"wrote: plan $SECOND") ;;
    *) WHY="turn 2 ($TURN) wrote the plan $SECOND while the Owner revised $PLAN, and its last message does not name the new plan alone: $SAID"; return 1 ;;
  esac
  passed "turn 2 (${TURN:0:12}): the Owner revised the seat's plan and the seat wrote ${SECOND:0:12}; the turn names ${SECOND:0:12} alone"
  # the booked check of the batch read (M2-14), as written: it reads the program at $CARGO_TARGET_DIR/debug/oneiron
  mkdir -p "$T/booked/debug" && ln -sf "$M1_PROGRAM" "$T/booked/debug/oneiron"
  ( cd "$ROOT" && CARGO_TARGET_DIR=$T/booked timeout 300 python3 -IB tools/review/test_m2_builder.py Builder.test_turn_names_an_existing_plan_revised_inside_it ) > "$T/booked.log" 2>&1 \
    || { WHY="the booked check Builder.test_turn_names_an_existing_plan_revised_inside_it: $(grep -m1 -E 'Error|error|FAIL' "$T/booked.log" | cut -c1-240)"; return 1; }
  passed "the booked check Builder.test_turn_names_an_existing_plan_revised_inside_it: $(tail -1 "$T/booked.log")"
}

WHY=""; TURN=""; END=""; SAID=""; PLAN=""; PIN=""
if turn_names_plan; then
  echo "turn_names_plan: green (as a seat through the keyed door with the hook lines as attach.sh prints them: a turn that only revised a plan written before it is Complete and names that plan in its write record; a turn in which another person revised it names only the seat's own new note; the booked check of M2-14 passes as written)"; exit 0
else echo "turn_names_plan: red (${WHY:-no answer})"; exit 1; fi
