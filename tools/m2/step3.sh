#!/usr/bin/env bash
# step3.sh: M2 STEP 3, "the lead asks in a room and is answered, and the room keeps its turns" (row m2-ask), on two of our
# machines. Host A is the machine it runs on; host B is reached by ssh at M1_HOST_B (unset: a second host on this machine,
# and the step stays red), as in tools/m1.
#   M1_PROGRAM=<oneiron> [M1_HOST_B=<ssh name>] bash tools/m2/step3.sh [--keep]
# The Owner makes the vault on A and joins B (tools/m1/lib.sh), makes the company's lead as step 1 makes a builder (an
# agent, the role member, both machines named for it, a key of its own), makes the company's room (scope.make_room) and
# adds the lead (scope.add_to_room). The lead asks: a turn in the room addressed to the Owner (talk.turn.post). The Owner,
# with his own key, lists his open asks (talk.read.asks: each in full, its text, its room, its asker) and answers the ask (a
# turn in its thread that names its message). The lead reads the answer in the ask's thread (talk.read.thread gives a
# thread's replies, not its trunk turn) and the Owner's list no longer holds the ask. The lead posts its turns (what it
# tried, and in that turn's thread what came out) and reads them back: the room (talk.read.room) gives each turn with its
# text and its thread, the thread gives what came out. Both hosts are stopped and started; the ask, its answer and the
# turns are read back as the lead on A and on B, and the ask is still not open on either. One line: "step 3 green: ..." or "step 3 red: <the first answer not expected>"; lines
# "passed: ..." come before it. --keep leaves both hosts' folders. Exit 0 green, 1 red, 2 usage.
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
exec < /dev/null
m1_config
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
T=$(mktemp -d /tmp/m2-step3.XXXXXX)
trap m1_cleanup EXIT

NAME=${M2_LEAD_NAME:-lead}
M2_INVITE='{"kind":"Agent","label":"@NAME@","lasts":86400000,"by_link":false,"asks_account":false}'
M2_ACCEPT='{"invitation":"@INVITATION@"}'
M2_ROLE='{"holder":{"kind":"Person","id":"@PERSON@"},"role":"member","reach":"Vault"}'
M2_NAME_AGENT='{"agent":"@PERSON@","machine":"@MACHINE@","moved_from":null}'
M2_ROOM_ADD='{"room":"@ROOM@","who":"@PERSON@","history":"Full","role":null}'
# a turn: the room, its thread and head, the turn it answers, the person it is addressed to
M2_TURN='{"placing":{"room":"@ROOM@","thread":@THREAD@,"head":@HEAD@,"answers":@ANSWERS@,"addressed":@TO@,"once_for":null,"continues":null,"regenerates":null,"started_session":null},"parts":[{"text":"@TEXT@","quote":null}],"end":"Complete"}'
M2_ASKS='null'
M2_ROOM_READ='{"room":"@ROOM@","after":null,"rows":null}'
ASK_TEXT="which pages do I read first, the scanned ledgers or the receipts"
ANSWER_TEXT="the receipts first, the ledgers after them"
TRIED_TEXT="tried: the receipts with the first reading model"
OUT_TEXT="came out: forty receipts read, three need a second look"
LEAD=""; KA=""; KB=""

# as_a / as_b <args...>: the program, in a session that holds only the lead's key folder and the path of the seats' side of
# the door, where a call is proved by the caller's own key alone (tools/m2/seat.sh)
as_a() { ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$T/a.seat" timeout "${M1_CALL_SECS:-60}" "$M1_PROGRAM" --as "$KA" "$@" ); }
as_b() {
  local q; q=$(printf '%q ' "$@")
  on_b "cd $TB && env -i PATH=/usr/bin:/bin ONEIRON_DOOR=$TB/b.seat timeout ${M1_CALL_SECS:-60} $TB/o --as $KB $q"
}
# owner_b <args...>: the program on B with the Owner's key there
owner_b() { ob --as "$TB/ann" "$@"; }
actor() { python3 -I -c '
import json, sys
a = json.load(open(sys.argv[1]))["receipt"]["actor"]
if a.get("kind") != "Person": sys.exit(1)
print(a["id"])' "$1" 2>/dev/null; }

# make_lead: the Owner's acts at A's door, as step 1 makes a builder
make_lead() {
  ask "people.invite of an agent on A" "$T/inv" oa call people.invite "$(fill "$M2_INVITE" NAME "$NAME")" || return 1
  local inv; inv=$(unwrap < "$T/inv" > "$T/inv.json" && jget "$T/inv.json" invitation) || { WHY="people.invite on A answered no invitation: $(first "$T/inv")"; return 1; }
  LEAD=$(jget "$T/inv.json" person) || { WHY="people.invite on A answered no person: $(first "$T/inv")"; return 1; }
  ask "people.accept of the agent's invitation on A" "$T/acc" oa call people.accept "$(fill "$M2_ACCEPT" INVITATION "$inv")" || return 1
  ask "grant.give_role of member to the lead on A" "$T/role" oa call grant.give_role "$(fill "$M2_ROLE" PERSON "$LEAD")" || return 1
  [ "$(jget "$T/role" answer)" = done ] || { WHY="grant.give_role of member to the lead on A did not answer done: $(first "$T/role")"; return 1; }
  local m; for m in "$A_MACHINE" "$B_MACHINE"; do
    ask "machine.name_agent of the lead for machine ${m:0:12} on A" "$T/named.$m" oa call machine.name_agent "$(fill "$M2_NAME_AGENT" PERSON "$LEAD" MACHINE "$m")" || return 1
  done
  KA=$T/lead
  ask "\`key new <folder> --person <lead>\` on A" "$T/key" oa key new "$KA" --person "$LEAD" || return 1
  local enrol; enrol=$(jget "$T/key" args_raw) || { WHY="\`key new --person\` on A printed no args_raw: $(first "$T/key")"; return 1; }
  local call; call="m2-lead-enrol-$(basename "$T")"
  oa call people.enrol_key --call "$call" --args-raw "$enrol" > "$T/a.enrol" 2> "$T/a.enrol.err" \
    || { WHY="people.enrol_key of the lead's key on A was refused: $(first "$T/a.enrol.err" "$T/a.enrol")"; return 1; }
  case "$(jget "$T/a.enrol" answer)" in
    done) passed "people.enrol_key of the lead's key on A answered done at once" ;;
    held) owners_confirm "$call" "$enrol" || return 1 ;;
    *) WHY="people.enrol_key of the lead's key on A answered neither done nor held: $(first "$T/a.enrol")"; return 1 ;;
  esac
  KB=$TB/lead
  if [ -n "$M1_HOST_B" ]; then
    scp -q -r -o BatchMode=yes "$KA" "$M1_HOST_B:$KB" 2> "$T/kb.err" || { WHY="the lead's key folder does not copy to B: $(first "$T/kb.err")"; return 1; }
  else cp -a "$KA" "$KB"; fi
}
# speaks <a|b> <secs>: people.read as the lead on that machine answers as the lead (on B once the enrolment is there)
speaks() {
  local side=$1 secs=$2 out=$T/$1.speaks t0; t0=$(date +%s)
  while :; do
    if [ "$side" = a ]; then M1_CALL_SECS=10 as_a call people.read null > "$out" 2> "$out.err" && break
    else M1_CALL_SECS=10 as_b call people.read null > "$out" 2> "$out.err" && break; fi
    grep -q 'people.key_not_bound' "$out.err" "$out" && [ $(( $(date +%s) - t0 )) -lt "$secs" ] \
      || { WHY="people.read on ${side^^} with the lead's key was refused: $(first "$out.err" "$out")"; return 1; }
    sleep 0.5
  done
  [ "$(actor "$out")" = "$LEAD" ] || { WHY="people.read on ${side^^} with the lead's key was answered as $(actor "$out"), not the lead $LEAD"; return 1; }
}
# post <who: lead_a|owner_a> <out> <room> <thread> <head> <answers: a message> <to> <text>: talk.turn.post; TURN is the new
# turn's id, MESSAGE its first message's
TURN=""; MESSAGE=""
post() {
  local who=$1 out=$T/$2 args; args=$(fill "$M2_TURN" ROOM "$3" THREAD "$4" HEAD "$5" ANSWERS "$6" TO "$7" TEXT "$8")
  case "$who" in
    lead_a) as_a call talk.turn.post --place "$PLACE" "$args" ;;
    owner_a) oa call talk.turn.post --place "$PLACE" "$args" ;;
  esac > "$out" 2> "$out.err" || { WHY="talk.turn.post by the $who on A was refused: $(first "$out.err" "$out")$(missing_of "$out.err" "$out")"; return 1; }
  TURN=$(unwrap < "$out" > "$out.json" && jget "$out.json" turn) || { WHY="talk.turn.post by the $who on A answered no turn: $(first "$out")"; return 1; }
  MESSAGE=$(python3 -I -c 'import json, sys; print(json.load(open(sys.argv[1]))["messages"][0])' "$out.json" 2>/dev/null) \
    || { WHY="talk.turn.post by the $who on A answered no message: $(first "$out")"; return 1; }
}
# thread_has <file> <turn id> <text>...: the printed thread page holds each turn id, and each text
thread_has() { python3 -I -c '
import json, sys
d = json.load(open(sys.argv[1])); d = d["output"] if isinstance(d, dict) and "output" in d else d
s = json.dumps(d)
ids, texts = sys.argv[2].split(","), sys.argv[3:]
sys.exit(0 if all(i in s for i in ids) and all(t in s for t in texts) else 1)' "$@" 2>/dev/null; }
# room_has <file> <turn=thread|-,...> <text>...: the printed room page holds each turn, in the thread named (-: on the
# trunk), and each text
room_has() { python3 -I -c '
import json, sys
d = json.load(open(sys.argv[1])); d = d["output"] if isinstance(d, dict) and "output" in d else d
turns = {t["turn"]: t for t in d["turns"]}
for pair in sys.argv[2].split(","):
    turn, thread = pair.split("=")
    if turn not in turns or turns[turn]["row"]["thread"] != (None if thread == "-" else thread): sys.exit(1)
s = json.dumps(d)
sys.exit(0 if all(t in s for t in sys.argv[3:]) else 1)' "$@" 2>/dev/null; }
# read_room <side: a|b> <as: lead|owner> <room> <turn=thread|-,...> <secs> <texts...>: talk.read.room gives them
read_room() {
  local side=$1 who=$2 room=$3 pairs=$4 secs=$5; shift 5
  local out=$T/$side.$who.room i args; args=$(fill "$M2_ROOM_READ" ROOM "$room")
  for i in $(seq 1 "$secs"); do
    case "$side.$who" in
      a.lead) as_a call talk.read.room --place "$PLACE" "$args" ;;
      b.lead) as_b call talk.read.room --place "$PLACE" "$args" ;;
      a.owner) oa call talk.read.room --place "$PLACE" "$args" ;;
      b.owner) owner_b call talk.read.room --place "$PLACE" "$args" ;;
    esac > "$out" 2> "$out.err"
    room_has "$out" "$pairs" "$@" && return 0
    sleep 1
  done
  WHY="talk.read.room on ${side^^} as the $who does not give the turns ${pairs//,/ and } (turn=thread) with their text in $secs s: $(first "$out.err" "$out")$(missing_of "$out.err" "$out")"; return 1
}
# read_thread <side: a|b> <as: lead|owner> <room> <thread> <ids,...> <secs> <texts...>: talk.read.thread finds them
read_thread() {
  local side=$1 who=$2 room=$3 th=$4 ids=$5 secs=$6; shift 6
  local out=$T/$side.$who.thread.${th:0:8} i args; args=$(fill "$M1_THREAD" ROOM "$room" TURN "$th")
  for i in $(seq 1 "$secs"); do
    case "$side.$who" in
      a.lead) as_a call talk.read.thread --place "$PLACE" "$args" ;;
      b.lead) as_b call talk.read.thread --place "$PLACE" "$args" ;;
      a.owner) oa call talk.read.thread --place "$PLACE" "$args" ;;
      b.owner) owner_b call talk.read.thread --place "$PLACE" "$args" ;;
    esac > "$out" 2> "$out.err"
    thread_has "$out" "$ids" "$@" && return 0
    sleep 1
  done
  WHY="talk.read.thread on ${side^^} as the $who does not give the turns ${ids//,/ and } of the thread ${th:0:12} with their text in $secs s: $(first "$out.err" "$out")$(missing_of "$out.err" "$out")"; return 1
}
# asks_of <side> <out>: the Owner's open asks on that machine (talk.read.asks)
asks_of() {
  if [ "$1" = a ]; then oa call talk.read.asks --place "$PLACE" "$M2_ASKS"; else owner_b call talk.read.asks --place "$PLACE" "$M2_ASKS"; fi > "$2" 2> "$2.err" \
    || { WHY="talk.read.asks on ${1^^} (the Owner's open asks) was refused: $(first "$2.err" "$2")$(missing_of "$2.err" "$2")"; return 1; }
}
# ask_listed <file> <ask> <room> <asker> <text>: the list holds the ask once, in full: its text, its room and its asker
ask_listed() { python3 -I -c '
import json, sys
d = json.load(open(sys.argv[1])); d = d["output"] if isinstance(d, dict) and "output" in d else d
d = d["asks"]
hits = [a for a in d if sys.argv[2] in json.dumps(a)]
if len(hits) != 1: sys.exit(1)
s = json.dumps(hits[0])
sys.exit(0 if all(w in s for w in sys.argv[3:]) else 1)' "$@" 2>/dev/null; }
ask_absent() { python3 -I -c '
import json, sys
d = json.load(open(sys.argv[1])); d = d["output"] if isinstance(d, dict) and "output" in d else d
d = d["asks"]
sys.exit(0 if isinstance(d, list) and sys.argv[2] not in json.dumps(d) else 1)' "$@" 2>/dev/null; }

restart_both() {
  stop_a; stop_b
  start_a --peer "$B_MACHINE=$(peer_door_of_b)" || return 1
  start_b --peer "$A_MACHINE=$(peer_door_of_a)" || return 1
}

step3() {
  need_a && need_pack notes && need_pack talk && need_b || return 1
  make_lead || return 1
  speaks a 30 || return 1
  ask "scope.make_room on A (the Owner makes the company's room)" "$T/rm" oa call scope.make_room --place "$PLACE" "$M1_MAKE_ROOM" || return 1
  local room; room=$(room_made "$T/rm") || { WHY="scope.make_room on A did not answer done with a room: $(first "$T/rm")"; return 1; }
  ask "scope.add_to_room of the lead on A" "$T/add" oa call scope.add_to_room --place "$PLACE" "$(fill "$M2_ROOM_ADD" ROOM "$room" PERSON "$LEAD")" || return 1
  [ "$(jget "$T/add" answer)" = done ] || { WHY="scope.add_to_room of the lead on A did not answer done: $(first "$T/add")"; return 1; }
  # the lead asks the Owner in the room
  post lead_a ask "$room" null null null "[{\"Person\":\"$OWNER\"}]" "$ASK_TEXT" || return 1; local q=$TURN qm=$MESSAGE
  [ "$(actor "$T/ask")" = "$LEAD" ] || { WHY="the lead's ask on A was posted as $(actor "$T/ask"), not the lead"; return 1; }
  asks_of a "$T/asks1" || return 1
  ask_listed "$T/asks1" "$q" "$room" "$LEAD" "$ASK_TEXT" \
    || { WHY="talk.read.asks on A (the Owner's open asks) does not list the lead's ask ${q:0:12} once, with its text, its room and its asker: $(unwrap < "$T/asks1" | head -c 300)"; return 1; }
  passed "the Owner's open asks on A list the lead's ask ${q:0:12} in full, with its room ${room:0:12}"
  post owner_a answer "$room" "\"$q\"" "\"$q\"" "\"$qm\"" "[{\"Person\":\"$LEAD\"}]" "$ANSWER_TEXT" || return 1; local an=$TURN
  read_thread a lead "$room" "$q" "$an" 30 "$ANSWER_TEXT" || return 1
  asks_of a "$T/asks2" || return 1
  ask_absent "$T/asks2" "$q" || { WHY="the lead's ask ${q:0:12} is still listed open on A after the Owner answered it: $(unwrap < "$T/asks2" | head -c 300)"; return 1; }
  passed "the lead read the Owner's answer ${an:0:12} on A and the ask is no longer open"
  # the lead's turns: what it tried, and in that turn's thread what came out
  post lead_a tried "$room" null "\"$q\"" null '[]' "$TRIED_TEXT" || return 1; local t1=$TURN
  post lead_a out "$room" "\"$t1\"" "\"$t1\"" null '[]' "$OUT_TEXT" || return 1; local t2=$TURN
  read_room a lead "$room" "$t1=-,$t2=$t1" 30 "$TRIED_TEXT" "$OUT_TEXT" || return 1
  read_thread a lead "$room" "$t1" "$t2" 30 "$OUT_TEXT" || return 1
  read_thread b lead "$room" "$t1" "$t2" 90 "$OUT_TEXT" || return 1
  passed "the lead's turns ${t1:0:12} and ${t2:0:12} read back with their thread on A, and the thread on B"
  # a stop and a start of both hosts; then all of it read back on A and on B
  restart_both || return 1
  speaks b 60 || return 1
  local s; for s in a b; do
    read_room "$s" lead "$room" "$q=-,$an=$q,$t1=-,$t2=$t1" 90 "$ASK_TEXT" "$ANSWER_TEXT" "$TRIED_TEXT" "$OUT_TEXT" || return 1
    read_thread "$s" lead "$room" "$q" "$an" 90 "$ANSWER_TEXT" || return 1
    read_thread "$s" lead "$room" "$t1" "$t2" 90 "$OUT_TEXT" || return 1
    asks_of "$s" "$T/asks3.$s" || return 1
    ask_absent "$T/asks3.$s" "$q" || { WHY="after a stop and a start the lead's ask ${q:0:12} is listed open again on ${s^^}: $(unwrap < "$T/asks3.$s" | head -c 300)"; return 1; }
    passed "after a stop and a start, the ask, its answer and the turns read back as the lead on ${s^^}, and the ask is not open"
  done
  if [ -z "$M1_HOST_B" ]; then
    WHY="all of it held on two hosts ON THIS MACHINE; no second machine: M1_HOST_B is not set (nor in $M1_CONF_FILE)"; return 1
  fi
  WHY="the lead asked in its room, the ask was listed in full with its room and answered by a second key, the lead read the answer and the ask was no longer open, its turns were read back with their thread, and all of it was read back on A and on B after a stop and a start (lead ${LEAD:0:12}, room ${room:0:12}, ask ${q:0:12} answered by ${an:0:12}, turns ${t1:0:12} and ${t2:0:12}; B is $M1_HOST_B)"
}

WHY=""
if step3; then echo "step 3 green: $WHY"; exit 0; else echo "step 3 red: ${WHY:-no answer}"; exit 1; fi
