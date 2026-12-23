#!/usr/bin/env bash
# recall_plan.sh: THE START HOOK'S RECALL BRINGS THE SEAT'S LIVE PLAN AND NO RAW TURN OF ITS OWN ROOM (row hole-recall-plan;
# ja-ocr's line of 09:29: a recall of 6 lines spent 3 on turns of the lead's own room and missed its plan). On ONE machine:
# host A, the machine it runs on.
#   [M1_PROGRAM=<oneiron>] bash tools/m2/recall_plan.sh [--keep]
# With no M1_PROGRAM, the program of this tree is built as tools/m2/room_newest.sh builds it. Its own vault on A, started
# with the seats' side of the door (tools/m2/seat.sh), the packs notes and talk installed (tools/m1/lib.sh). The Owner
# makes a room, registers the kinds plan and result (notes.kind.register) and makes a seat as ja-ocr's lead is made (an
# agent let in, the role member, its machine named, its key made and enrolled, in the room). Then the seat, with its key
# folder and the seats' side alone, through the keyed door: it writes a plan note (notes.create) and edits it once
# (memory.edit_document, which answers the edited version's pin); writes four result notes; keeps three turns in its room
# with the two hook lines as tools/m2/attach.sh prints them (the four variables, `hook start --query "$TASK"`, then
# `printf 'asked: ...\ndone and said: ...' | hook end`), each turn saying the result notes' words. Then hook start for a
# fourth turn, with words of the results and none of the plan: its first recall line is the plan note's, with its id, its
# kind and the edited version's pin; the result notes are recalled; and no recall line is a turn of the room. One line:
# "recall_plan: green (...)" or "recall_plan: red (<the first answer that was not the expected one>)"; lines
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
M1_HOST_B=""
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
T=$(mktemp -d /tmp/m2-recall-plan.XXXXXX)
trap m1_cleanup EXIT

M2_INVITE='{"kind":"Agent","label":"lead","lasts":86400000,"by_link":false,"asks_account":false}'
M2_ACCEPT='{"invitation":"@INVITATION@"}'
M2_ROLE='{"holder":{"kind":"Person","id":"@PERSON@"},"role":"member","reach":"Vault"}'
M2_NAME_AGENT='{"agent":"@PERSON@","machine":"@MACHINE@","moved_from":null}'
M2_ROOM_ADD='{"room":"@ROOM@","who":"@PERSON@","history":"Full","role":null}'
M2_KIND='{"kind":"@KIND@","name":"@NAME@","extraction":"allowed","level":"vault","retention":"durable","archive_after_days":null}'
M2_NOTE='{"kind":"@KIND@","title":"@TITLE@","text":"@TEXT@","tags":[],"about":[],"overrides":{"extraction":null,"level":null,"retention":null,"archive_after_days":null},"source":"Observed","written_from":[],"origin":null}'
M2_EDIT='{"entity":"@NOTE@","offset":0,"remove":@REMOVE@,"insert":"@TEXT@","source":"Observed","written_from":[]}'
FIRST_TEXT="the plan of the lead: sort the batch by publisher, then train the small model on the sorted pages"
PLAN_TEXT="the plan of the lead, revised: sort the batch by publisher, train the small model on the sorted pages, and publish the card once the score holds"
# the results' words: none of them is in the plan
RESULTS=("furigana recall on the vertical shinbun scans rose to 0.91"
         "furigana recall on the vertical manga scans stayed at 0.84"
         "ruby alignment of the vertical shinbun columns held in every scan"
         "ruby alignment of the vertical manga balloons broke on two scans")
QUERY="furigana ruby vertical shinbun manga scans recall alignment"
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
    ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_REPLY_VIEW=whole "${four[@]}" timeout "${M1_CALL_SECS:-120}" "$M1_PROGRAM" hook start --query "$TASK" )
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
  local call; call="m2-recall-plan-enrol-$(basename "$T")"
  oa call people.enrol_key --call "$call" --args-raw "$enrol" > "$T/a.enrol" 2> "$T/a.enrol.err" \
    || { WHY="people.enrol_key of the seat's key on A was refused: $(first "$T/a.enrol.err" "$T/a.enrol")"; return 1; }
  case "$(jget "$T/a.enrol" answer)" in
    done) ;;
    held) owners_confirm "$call" "$enrol" || return 1 ;;
    *) WHY="people.enrol_key of the seat's key on A answered neither done nor held: $(first "$T/a.enrol")"; return 1 ;;
  esac
  passed "the seat ${SEAT:0:12} on A: let in, the role member, its machine named, in the room, its key enrolled"
}

# writes <kind> <title> <text> <file>: notes.create as the seat through the keyed door; NOTE its id
NOTE=""
writes() {
  ask "notes.create of a $1 note as the seat" "$4" as_a call notes.create --place "$PLACE" "$(fill "$M2_NOTE" KIND "$1" TITLE "$2" TEXT "$3")" || return 1
  NOTE=$(out "$4" note) || { WHY="notes.create of a $1 note as the seat did not answer done: $(first "$4")"; return 1; }
}

recall_plan() {
  build || return 1
  need_a && need_pack notes && need_pack talk || return 1
  own_key_only a || return 1
  ask "scope.make_room on A" "$T/rm" oa call scope.make_room --place "$PLACE" "$M1_MAKE_ROOM" || return 1
  ROOM=$(room_made "$T/rm") || { WHY="scope.make_room on A did not answer done with a room: $(first "$T/rm")"; return 1; }
  local k
  for k in plan result; do
    ask "notes.kind.register of the kind $k on A" "$T/kind.$k" oa call notes.kind.register --place "$PLACE" "$(fill "$M2_KIND" KIND "$k" NAME "${k^}")" || return 1
    [ "$(jget "$T/kind.$k" answer)" = done ] || { WHY="notes.kind.register of the kind $k did not answer done: $(first "$T/kind.$k")"; return 1; }
  done
  make_seat || return 1
  # the plan, written and edited once
  writes plan "The plan" "$FIRST_TEXT" "$T/plan" || return 1
  local plan=$NOTE p1 p2; p1=$(out "$T/plan" pin)
  ask "memory.edit_document of the plan as the seat" "$T/edit" as_a call memory.edit_document --place "$PLACE" "$(fill "$M2_EDIT" NOTE "$plan" REMOVE "${#FIRST_TEXT}" TEXT "$PLAN_TEXT")" || return 1
  p2=$(out "$T/edit" pin)
  [ -n "$p2" ] && [ "$p2" != "$p1" ] && [ "$p2" != null ] || { WHY="memory.edit_document of the plan answered no pin of its own (the first is $p1): $(first "$T/edit")"; return 1; }
  passed "the seat wrote the plan ${plan:0:12} (pin ${p1:0:12}) and edited it once (pin ${p2:0:12})"
  # four results
  local i results=()
  for i in 0 1 2 3; do
    writes result "Result $((i + 1))" "${RESULTS[$i]}" "$T/result.$i" || return 1
    results+=("$NOTE")
  done
  passed "the seat wrote four result notes"
  # three turns kept in the room, each opened and kept with the hook lines as attach.sh prints them, saying the results
  local kept=()
  for i in 0 1 2; do
    hooks start "turn $((i + 1)): read the vertical scans" > "$T/start.$i" 2> "$T/start.$i.err"
    grep -q . "$T/start.$i.err" && { WHY="hook start of turn $((i + 1)) said: $(first "$T/start.$i.err")"; return 1; }
    hooks end "turn $((i + 1)): read the vertical scans" "${RESULTS[$i]}; ${RESULTS[$(( (i + 1) % 4 ))]}; ${RESULTS[$(( (i + 2) % 4 ))]}" > "$T/end.$i" 2> "$T/end.$i.err"
    local turn; turn=$(sed -n 's/^kept turn \([0-9a-f]*\) in room .*/\1/p' "$T/end.$i")
    [ -n "$turn" ] || { WHY="hook end of turn $((i + 1)) kept no turn: $(first "$T/end.$i.err" "$T/end.$i")"; return 1; }
    kept+=("$turn")
  done
  passed "three turns kept in the room ${ROOM:0:12} with the hook lines as attach.sh prints them, each saying the results' words"
  # the fourth turn's start
  hooks start "$QUERY" > "$T/fourth" 2> "$T/fourth.err"
  grep -q . "$T/fourth.err" && { WHY="hook start of the fourth turn said: $(first "$T/fourth.err")"; return 1; }
  local lines first; lines=$(grep -E '^- ' "$T/fourth"); first=$(printf '%s\n' "$lines" | head -1)
  [ -n "$lines" ] || { WHY="hook start of the fourth turn recalled nothing: $(first "$T/fourth")"; return 1; }
  case "$first" in
    "- note $plan:"*"a note of kind plan"*"at its version $p2"*) ;;
    *) WHY="the first recall line of the fourth turn is not the plan $plan at its edited version $p2: $(printf '%s' "$first" | head -c 300)"; return 1 ;;
  esac
  printf '%s\n' "$first" | grep -qF "${PLAN_TEXT:0:60}" || { WHY="the plan's line does not give the plan's edited text: $(printf '%s' "$first" | head -c 300)"; return 1; }
  passed "the fourth turn's first recall line is the plan ${plan:0:12} at its edited version ${p2:0:12}, with its kind and its edited text"
  printf '%s\n' "$lines" | grep -q '^- turn ' && { WHY="a recall line of the fourth turn is a turn of the room: $(printf '%s\n' "$lines" | grep -m1 '^- turn ' | head -c 300)"; return 1; }
  local t; for t in "${kept[@]}"; do
    printf '%s\n' "$lines" | grep -q "$t" && { WHY="a recall line of the fourth turn names the kept turn $t"; return 1; }
  done
  local r n=0; for r in "${results[@]}"; do
    printf '%s\n' "$lines" | grep -q "^- note $r: .*a note of kind result" && n=$((n + 1))
  done
  [ "$n" -ge 1 ] || { WHY="the fourth turn's recall holds no result note: $(first "$T/fourth")"; return 1; }
  passed "no recall line of the fourth turn is a turn of the room; $n of the four result notes are recalled, each with its id and kind ($(printf '%s\n' "$lines" | wc -l) lines)"
  RECALLED=$n; LINES=$(printf '%s\n' "$lines" | wc -l)
}

WHY=""; RECALLED=0; LINES=0
if recall_plan; then
  echo "recall_plan: green (as a seat through the keyed door with the hook lines as attach.sh prints them: the fourth turn's recall holds the plan first at its edited version, $RECALLED of four result notes and no turn of the room's three, $LINES lines)"; exit 0
else echo "recall_plan: red (${WHY:-no answer})"; exit 1; fi
