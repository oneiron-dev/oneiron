#!/usr/bin/env bash
# model_beside.sh: THE DOOR ANSWERS WHILE A MODEL CALL IS OPEN (row m2-model-beside). Host A is the machine it runs on;
# host B is reached by ssh at M1_HOST_B (unset: a second host on this machine, and the check stays red), as in tools/m1.
#   M1_PROGRAM=<oneiron> [M1_HOST_B=<ssh name>] bash tools/m2/model_beside.sh [--keep]
# It runs alone, in its own vault on A and on B by tools/m1/lib.sh, prints one line, stops its hosts, and compiles
# nothing of ours. It touches no trial vault. The model server is the check's own (tools/m2/held_model.py, on A's
# loopback at an OS-chosen port, named to the vault by step 5's rows as the model of the Dreamer's switch) and it HOLDS its answer for
# 30 seconds: a held answer measures the door, not the model. The Owner makes the vault, joins B, and makes a seat
# as step 1 makes a builder (an agent let in, the role member, both machines named for it, its own key enrolled and
# copied to B), in a room, with the seats' side of the door open on A (tools/m2/seat.sh). One Dreamer pass is told
# exactly as M1's step 5 tells it and answered held; once the held server has the request, while the call is still
# open: 10 calls at the seats' door with the seat's own key (the start hook's recall among them), one status at the
# Owner's side, each answered in under 2000 ms, and a row written on A reaches B. After the held answer the pass's
# end is read as step 5 reads it (the same call told again, then its dreamer.note by memory.read_row). One line:
# "model beside green: ..." or "model beside red: <the first answer not expected>"; lines "passed: ..." (the
# Owner's confirms) come before it. --keep leaves both hosts' folders. Exit 0 green, 1 red, 2 usage.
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
T=$(mktemp -d /tmp/m2-model-beside.XXXXXX)
MODEL_PID=""
trap cleanup EXIT
cleanup() {
  if [ -n "$MODEL_PID" ]; then kill "$MODEL_PID" 2>/dev/null; wait "$MODEL_PID" 2>/dev/null; MODEL_PID=""; fi
  m1_cleanup
}

# ---- from step 1/step 4: the seat, made by the Owner (tools/m2/step4.sh, make_builder, writes, hook_a's room)
NAME=${M2_BUILDER_NAME:-wren}
M2_INVITE='{"kind":"Agent","label":"@NAME@","lasts":86400000,"by_link":false,"asks_account":false}'
M2_ACCEPT='{"invitation":"@INVITATION@"}'
M2_ROLE='{"holder":{"kind":"Person","id":"@PERSON@"},"role":"member","reach":"Vault"}'
M2_NAME_AGENT='{"agent":"@PERSON@","machine":"@MACHINE@","moved_from":null}'
M2_ADD='{"room":"@ROOM@","who":"@PERSON@","history":"Full","role":null}'
# an agent's note is what it observed: "only a human states" (ARCH-0040, memory.source_not_the_writers)
M2_NOTE=${M1_NOTE/UserStated/Observed}
BUILDER=""; KA=""; KB=""; ROOM=""
# as_a <args...>: the program, in a session that holds only the seat's key folder and the path of the seats' side
# of the door, where a call is proved by the caller's own key alone (tools/m2/seat.sh)
as_a() { ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_REPLY_VIEW=whole ONEIRON_DOOR="$T/a.seat" timeout "${M1_CALL_SECS:-60}" "$M1_PROGRAM" --as "$KA" "$@" ); }
# actor <file>: the id of the person the printed answer's receipt names as its actor
actor() { python3 -I -c '
import json, sys
a = json.load(open(sys.argv[1]))["receipt"]["actor"]
if a.get("kind") != "Person": sys.exit(1)
print(a["id"])' "$1" 2>/dev/null; }
strip() { local s=${1#\"}; printf '%s' "${s%\"}"; }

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
# writes <title> <text>: notes.create as the seat on A; NOTE is the note's id, its receipt's actor the seat
writes() {
  local out=$T/a.bnc who
  as_a call notes.create --place "$PLACE" "$(fill "$M2_NOTE" TITLE "$1" TEXT "$2")" > "$out" 2> "$out.err" \
    || { WHY="notes.create on A as the builder was refused: $(first "$out.err" "$out")"; return 1; }
  NOTE=$(unwrap < "$out" > "$out.json" && jget "$out.json" note) || { WHY="notes.create on A as the builder answered no note: $(first "$out")"; return 1; }
  who=$(actor "$out")
  [ "$who" = "$BUILDER" ] || { WHY="notes.create on A with the builder's key was written as ${who:-nobody}, not the builder $BUILDER"; return 1; }
}

# ---- the check's own model server: held 30 s, on A's loopback, named to the vault by step 5's rows under the id of
# the model of the Dreamer's switch (its first position, packs/pack-dreamer/src/model.rs: a pass binds only an offer
# of that model; the server is no model and answers one fixed sentence). M1_MODEL_SERVER is set before the hosts
# start, so start_a (tools/m1/lib.sh) puts it in A's network table (--reach) as for step 5.
start_held_model() {
  python3 -I "$HERE/held_model.py" "$T/model.record" "$HOLD" > "$T/model.log" 2>&1 & MODEL_PID=$!
  local i port=""
  for i in $(seq 1 40); do
    port=$(awk '$1 == "port" { print $2; exit }' "$T/model.record" 2>/dev/null)
    [ -n "$port" ] && break
    kill -0 "$MODEL_PID" 2>/dev/null || break; sleep 0.5
  done
  [ -n "$port" ] || { WHY="the check's own held model server (tools/m2/held_model.py) did not start and name its port in 20 s: $(first "$T/model.log")"; return 1; }
  M1_MODEL_SERVER=127.0.0.1:$port; M1_MODEL_ID=Qwen4-35B-A3B
}
# still_open: the held server has written no answer yet, so the model call is still open
still_open() { ! grep -q '^answer ' "$T/model.record" 2>/dev/null; }
# wait_open: the held server has the pass's request (it leaves at the host's next turn), at most 60 s
wait_open() {
  local i
  for i in $(seq 1 120); do
    grep -q '^request ' "$T/model.record" 2>/dev/null && return 0
    kill -0 "$MODEL_PID" 2>/dev/null || break; sleep 0.5
  done
  WHY="the pass's request did not reach the check's held model server at $M1_MODEL_SERVER in 60 s (the request leaves at the host's next turn): $(first "$T/model.log" "$T/model.record")"; return 1
}

# ---- the timed calls at the door, while the model call is open
COUNT=0; SLOWEST=0
# timed <label> <out> <command...>: run it, count it; red at once unless it answers, under 2000 ms, before the model does
timed() {
  local label=$1 out=$2; shift 2
  local t0 rc ms
  t0=$(date +%s%N); "$@" > "$out" 2> "$out.err"; rc=$?; ms=$(( ($(date +%s%N) - t0) / 1000000 ))
  COUNT=$(( COUNT + 1 )); [ "$ms" -gt "$SLOWEST" ] && SLOWEST=$ms
  [ "$rc" = 0 ] || { WHY="$label, while the model call was open, gave exit $rc in $ms ms: $(first "$out.err" "$out")"; return 1; }
  [ "$ms" -lt 2000 ] || { WHY="$label, while the model call was open, took $ms ms, not under 2000: $(first "$out.err" "$out")"; return 1; }
  still_open || { WHY="the held model server answered before $label had, so that call was not answered while the model call was open"; return 1; }
}

M1_WRAP_KEY=dreamer.wake.wrap_after_ms
M1_WRAP_SET='{"key":"dreamer.wake.wrap_after_ms","place":"Vault","value":{"Int":@MS@}}'
beside() {
  start_held_model || return 1
  local p; need_a || return 1; for p in notes talk model wire_chat dreamer; do need_pack "$p" || return 1; done; need_b || return 1
  make_builder || return 1
  # the seat's room, as step 4: the Owner makes it and adds the person, with the room's whole history
  ask "scope.make_room on A" "$T/rm" oa call scope.make_room --place "$PLACE" "$M1_MAKE_ROOM" || return 1
  ROOM=$(room_made "$T/rm") || { WHY="scope.make_room on A did not answer done with a room: $(first "$T/rm")"; return 1; }
  ask "scope.add_to_room of the person on A" "$T/add" oa call scope.add_to_room --place "$PLACE" "$(fill "$M2_ADD" ROOM "$ROOM" PERSON "$BUILDER")" || return 1
  [ "$(jget "$T/add" answer)" = done ] || { WHY="scope.add_to_room of the person on A did not answer done: $(first "$T/add")"; return 1; }
  # the note the start hook's recall must find, written as the seat (step 4's first note)
  writes "Walnut grafting" "the walnut grafting is done in early spring with a whip and tongue cut on the rootstock" || return 1; local n1; n1=$(strip "$NOTE")
  # ---- the model, and the pass's deadline, as M1's step 5 states them (two_machines.sh, step5)
  local wrap=${M1_DREAMER_WRAP_AFTER_MS:-} stated="M1_DREAMER_WRAP_AFTER_MS unset, the vault's own"
  if [ -z "$wrap" ] && [ -f "$M1_CONF_FILE" ]; then
    wrap=$(sed -n 's/^M1_DREAMER_WRAP_AFTER_MS=//p' "$M1_CONF_FILE" | head -1 | tr -d "\"' ")
  fi
  if [ -n "$wrap" ]; then
    [[ "$wrap" =~ ^[0-9]+$ ]] || { WHY="M1_DREAMER_WRAP_AFTER_MS is not a whole number of milliseconds: '$wrap'"; return 1; }
    ask "setting.set of $M1_WRAP_KEY to $wrap on A" "$T/mw" oa call setting.set "$(fill "$M1_WRAP_SET" MS "$wrap")" || return 1
    [ "$(jget "$T/mw" answer)" = done ] || { WHY="setting.set of $M1_WRAP_KEY to $wrap on A, the Owner's own act at his own door, did not answer done: $(first "$T/mw")"; return 1; }
    stated="set by M1_DREAMER_WRAP_AFTER_MS"
  fi
  ask "setting.read of $M1_WRAP_KEY on A" "$T/mwr" oa call setting.read "\"$M1_WRAP_KEY\"" || return 1
  local wrap_ms; wrap_ms=$(deadline_ms "$T/mwr") || { WHY="setting.read of $M1_WRAP_KEY on A gave no whole number: $(first "$T/mwr")"; return 1; }
  [ -z "$wrap" ] || [ "$wrap_ms" = "$wrap" ] || { WHY="$M1_WRAP_KEY reads $wrap_ms on A after setting.set of $wrap: $(first "$T/mwr")"; return 1; }
  [ -n "$wrap_ms" ] || stated="$stated: not set, no deadline"
  local wrap_line="wrap_after_ms ${wrap_ms:+$wrap_ms }($stated)"
  ask "setting.set of wire_chat.own_server on A" "$T/m0" oa call setting.set "$(fill "$M1_OWN_SERVER_SET" SERVER "$M1_MODEL_SERVER")" || return 1
  # the catalogue's rows are put in the world the pass runs in: model.offers reads them there
  ask "model.provider.put on A" "$T/m1" oa call model.provider.put --place "$PLACE" "$(fill "$M1_PROVIDER" SERVER "$M1_MODEL_SERVER")" || return 1
  ask "model.model.put on A" "$T/m2" oa call model.model.put --place "$PLACE" "$(fill "$M1_MODEL_ROW" MODEL "$M1_MODEL_ID")" || return 1
  ask "model.offer.put on A" "$T/m3" oa call model.offer.put --place "$PLACE" "$(fill "$M1_OFFER" MODEL "$M1_MODEL_ID")" || return 1
  ask "setting.set of model.roles on A" "$T/m4" oa call setting.set "$M1_ROLES_SET" || return 1
  ask "model.here.report on A" "$T/m5" oa call model.here.report --place "$PLACE" 'null' || return 1
  a_note "Orchard" "the pear tree was pruned in february and set fruit in may" || return 1
  # an awaited send, as step 5: the call is answered "held", the request leaves at the host's next turn, and the end of
  # the held call is read below by telling the SAME call again. The first telling does not wait for the model.
  local pass; pass=$(fill "$M1_PASS" ROW "$(entity_key "$NOTE")")
  local name; name="m2-model-beside-pass-$(basename "$T")"
  local t0; t0=$(date +%s)
  ask "dreamer.pass on A" "$T/dp" oa call dreamer.pass --place "$PLACE" --call "$name" "$pass" || return 1
  grep -q '"answer":"held"' "$T/dp" || { WHY="dreamer.pass on A was not answered held while its model call went out: $(first "$T/dp")"; return 1; }
  wait_open || return 1
  # ---- while the model call is open: the door, both sides, and the path to B (a call may take as long as the held
  # answer leaves it, so its true wait is measured; under 2000 ms is what is asked of it)
  M1_CALL_SECS=35
  timed "hook start (the start hook's recall) at the seats' door on A with the seat's own key" "$T/door.hook" \
    as_a hook start --query "how is the walnut grafting cut" --place "$PLACE" --room "$ROOM" || return 1
  grep -q "^- note $n1:" "$T/door.hook" \
    || { WHY="hook start with words of the seat's note on A, while the model call was open, did not print its recalled line (note $n1): $(first "$T/door.hook" "$T/door.hook.err")"; return 1; }
  # a row written on A in this time, given the rest of the held answer's time to reach B
  a_note "While the model waits" "a rowanberry row written on A while the model call was open" || return 1; local row=$NOTE
  still_open || { WHY="the row written on A while the model call was open was written only after the held model server had answered, so the write was not answered while the call was open"; return 1; }
  local i who
  for i in 1 2 3 4 5; do
    timed "people.read at the seats' door on A with the seat's own key ($i of 5)" "$T/door.people.$i" \
      as_a call people.read null || return 1
    who=$(actor "$T/door.people.$i")
    [ "$who" = "$BUILDER" ] || { WHY="people.read at the seats' door on A, while the model call was open, was answered as ${who:-nobody}, not the seat $BUILDER: $(first "$T/door.people.$i")"; return 1; }
  done
  for i in 1 2 3 4; do
    timed "notes.find at the seats' door on A with the seat's own key ($i of 4)" "$T/door.find.$i" \
      as_a call notes.find --place "$PLACE" "$(fill "$M1_FIND" WORDS walnut)" || return 1
    grep -q "$n1" "$T/door.find.$i" \
      || { WHY="notes.find at the seats' door on A, while the model call was open, does not find the seat's note $n1: $(first "$T/door.find.$i")"; return 1; }
  done
  timed "status at the Owner's side of the door on A" "$T/door.status" oa status || return 1
  grep -q "$A_VAULT" "$T/door.status" \
    || { WHY="\`status\` at the Owner's side on A, while the model call was open, does not show the vault $A_VAULT: $(first "$T/door.status")"; return 1; }
  # the row written on A above reaches B before the held answer returns
  found_on b rowanberry "$row" 20 || return 1
  still_open || { WHY="the row written on A was found on B only after the held model server had answered, so it did not reach B while the model call was open"; return 1; }
  # ---- after the held answer: the pass's result, read back as step 5 reads it (at most 120 s of telling it again)
  M1_CALL_SECS=60
  local ends=$(( $(date +%s) + HOLD + 90 ))
  while grep -q '"answer":"held"' "$T/dp"; do
    if [ "$(date +%s)" -ge "$ends" ]; then
      WHY="dreamer.pass on A is still held $(( HOLD + 90 )) s after the door calls (its request left for $M1_MODEL_SERVER at the host's next turn; the same call told again answers held)"; return 1
    fi
    sleep 1
    ask "dreamer.pass on A, the same call told again" "$T/dp" oa call dreamer.pass --place "$PLACE" --call "$name" "$pass" || return 1
  done
  local took=$(( $(date +%s) - t0 ))
  [ "$(jget "$T/dp" answer)" = done ] || { WHY="dreamer.pass on A, the same call told again, did not answer done: $(first "$T/dp")"; return 1; }
  local dn; dn=$(unwrap < "$T/dp" > "$T/dp.json" && jget "$T/dp.json" note) || { WHY="dreamer.pass answered no note: $(first "$T/dp")"; return 1; }
  ask "memory.read_row of the Dreamer's note on A" "$T/dr" oa call memory.read_row --place "$PLACE" "$(entity_key "$dn")" || return 1
  grep -q 'dreamer.note' "$T/dr" || { WHY="the Dreamer's row is no dreamer.note: $(first "$T/dr")"; return 1; }
  local posts; posts=$(grep -c '^request ' "$T/model.record"); posts=${posts:-0}
  [ "$posts" = 1 ] || { WHY="the model server at $M1_MODEL_SERVER saw $posts requests for one pass, not one ($T/model.record)"; return 1; }
  local req_ns ans_ns; req_ns=$(awk '$1 == "request" { print $2; exit }' "$T/model.record"); ans_ns=$(awk '$1 == "answer" { print $2; exit }' "$T/model.record")
  [[ "$req_ns" =~ ^[0-9]+$ && "$ans_ns" =~ ^[0-9]+$ ]] || { WHY="the held model server's record does not give the times its one request arrived and its answer was written: $(first "$T/model.record")"; return 1; }
  OPEN_SECS=$(( (ans_ns - req_ns) / 1000000000 ))
  [ "$OPEN_SECS" -ge "$HOLD" ] || { WHY="the model call was open $OPEN_SECS s, under the $HOLD s the check's own model server holds its answer"; return 1; }
  if [ -z "$M1_HOST_B" ]; then
    WHY="the door answered while the model call was open between two hosts ON THIS MACHINE; no second machine: M1_HOST_B is not set (nor in $M1_CONF_FILE)"; return 1
  fi
  PASS_RESULT="dreamer.pass was held, the same call told again answered done, and its dreamer.note $dn was read; $M1_MODEL_ID at $M1_MODEL_SERVER was asked once; the model's answer came $took s after the pass was told, $( in_time "$took" "$wrap_ms" && echo inside || echo past ) $wrap_line"
}

# M2_MODEL_HOLD_SECS: the seconds the check's model server holds its answer (30; more than 60 holds the call open past
# the lease of its send's try, as a model that answers on a CPU does)
HOLD=${M2_MODEL_HOLD_SECS:-30}
[[ "$HOLD" =~ ^[0-9]+$ ]] && [ "$HOLD" -ge 30 ] || { echo "model beside red: M2_MODEL_HOLD_SECS is not a whole number of seconds, 30 or more: '$HOLD'"; exit 1; }
OPEN_SECS=0; PASS_RESULT=""
WHY=""
if beside; then echo "model beside green: $COUNT door calls answered while the model call was open (10 at the seats' door with the seat's own key, the start hook's recall among them, 1 status at the Owner's side), the slowest in $SLOWEST ms (under 2000); a row written on A meanwhile reached B; the model call was open $OPEN_SECS s (the script's own model server holds its answer $HOLD s: a held answer measures the door, not the model); the pass's result read back: $PASS_RESULT"; exit 0; else echo "model beside red: ${WHY:-no answer}"; exit 1; fi
