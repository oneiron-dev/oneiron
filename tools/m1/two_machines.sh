#!/usr/bin/env bash
# two_machines.sh: THE TEST OF M1 ("we can run the vault") as the commands of the door, on two of our machines. Host A is the
# machine it runs on; host B is reached by ssh at M1_HOST_B (unset: a second host on this machine, and step 2 stays red).
#   M1_PROGRAM=<oneiron or host-node> [M1_NODE=<host-node>] [M1_HOST_B=<ssh name>] bash tools/m1/two_machines.sh [--steps 2,4,5,6,8] [--keep]
# It prints one line per step asked, in order: "step N green: <what ran>" or "step N red: <the first answer that was not the
# expected one>", naming the missing piece when the answer shows it. Steps 1, 3 and 7 are the grader's (m1_steps.sh runs this
# script for 2, 4, 5, 6 and 8). Each step stops at its first unexpected answer; the steps share one vault on A (and one on B).
#   step 2  a second machine joins and rows travel both ways            step 4  a turn posted and read back with its thread
#   step 5  one Dreamer pass asks a model of our own and writes its row  step 6  the encryption policy stated, one seal, one open
#   step 8  the 24 hours: reads the record of tools/m1/day.sh (it runs the loop; this script never waits a day)
# Configuration beyond the environment: the file $M1_CONFIG (default ~/.config/oneiron/m1.env), lines NAME=value, for
# M1_HOST_B, M1_MODEL_SERVER (host:port of a chat-completions server of our own), M1_MODEL_ID and M1_DAY_DIR.
# --keep leaves both hosts' folders (their paths on standard error). Exit 0 when every step asked is green, else 1; 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=lib.sh
. "$HERE/lib.sh"

STEPS=2,4,5,6,8
while [ $# -gt 0 ]; do
  case "$1" in
    --steps) STEPS=${2:-}; shift 2 ;;
    --keep) M1_KEEP=1; shift ;;
    *) sed -n '2,15p' "$0"; exit 2 ;;
  esac
done
for s in ${STEPS//,/ }; do case "$s" in 2|4|5|6|8) ;; *) echo "--steps takes 2, 4, 5, 6 and 8" >&2; exit 2 ;; esac; done
# No input of its own: each ssh to B would read the caller's standard input (the grader feeds its steps to `bash -s`
# on the build host, and an ssh here ate the rest of them); `pair answer` is handed its offer by a redirect.
exec < /dev/null
m1_config
M1_PROGRAM=${M1_PROGRAM:-}
# a program named relative to where this was started is still found from each host's own folder
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
T=$(mktemp -d /tmp/m1-two.XXXXXX)
trap m1_cleanup EXIT

# ---- STEP 2: a second machine joins, and rows travel both ways (design (d)5, (e)2)
step2() {
  need_a && need_pack notes && need_b || return 1
  b_note "From B" "the plum tree on the north wall flowers first" || return 1; local nb=$NOTE
  found_on a plum "$nb" 90 || return 1
  a_note "From A" "the quince by the gate fruits late" || return 1; local na=$NOTE
  found_on b quince "$na" 90 || return 1
  if [ -z "$M1_HOST_B" ]; then
    WHY="rows travel both ways between two hosts ON THIS MACHINE (A's note found on B, B's on A); no second machine: M1_HOST_B is not set (nor in $M1_CONF_FILE)"
    return 1
  fi
  WHY="B ($M1_HOST_B) joined vault $A_VAULT; a note written on each machine was found by notes.find on the other"
}

# ---- STEP 4: a conversation (design (e)4): a turn posted and read back with its thread
step4() {
  need_a && need_pack talk || return 1
  local room; room=$(firststr "$PLACE") || { WHY="the place \`id\` drew holds no id for a room: $PLACE"; return 1; }
  ask "talk.turn.post on A" "$T/t1" oa call talk.turn.post --place "$PLACE" "$(fill "$M1_TURN" ROOM "$room" THREAD null HEAD null TEXT "shall we plant the beans this week")" || return 1
  local turn; turn=$(unwrap < "$T/t1" > "$T/t1.json" && jget "$T/t1.json" turn) || { WHY="talk.turn.post answered no turn: $(first "$T/t1")"; return 1; }
  ask "talk.turn.post of a reply in the thread on A" "$T/t2" oa call talk.turn.post --place "$PLACE" "$(fill "$M1_TURN" ROOM "$room" THREAD "\"$turn\"" HEAD "\"$turn\"" TEXT "yes, after the rain on thursday")" || return 1
  ask "talk.read.thread on A" "$T/th" oa call talk.read.thread --place "$PLACE" "$(fill "$M1_THREAD" ROOM "$room" TURN "$turn")" || return 1
  grep -q "$turn" "$T/th" && grep -q "thursday" "$T/th" \
    || { WHY="talk.read.thread does not give the turn and its reply: $(first "$T/th")"; return 1; }
  WHY="a turn and its reply posted (talk.turn.post) and read back with the thread (talk.read.thread)"
}

# ---- STEP 5: one Dreamer pass against a model of our own (design (e)5, MODEL-CALL-DESIGN (c) and (e))
step5() {
  need_a || return 1
  [ -n "$M1_MODEL_SERVER" ] && [ -n "$M1_MODEL_ID" ] \
    || { WHY="no model server of our own is named: M1_MODEL_SERVER (host:port) and M1_MODEL_ID are not set (nor in $M1_CONF_FILE); the Orchestrator starts one for the grader"; return 1; }
  local p; for p in notes model wire_chat dreamer; do need_pack "$p" || return 1; done
  ask "setting.set of wire_chat.own_server on A" "$T/m0" oa call setting.set "$(fill "$M1_OWN_SERVER_SET" SERVER "$M1_MODEL_SERVER")" || return 1
  # the catalogue's rows are put in the world the pass runs in: model.offers reads them there
  ask "model.provider.put on A" "$T/m1" oa call model.provider.put --place "$PLACE" "$(fill "$M1_PROVIDER" SERVER "$M1_MODEL_SERVER")" || return 1
  ask "model.model.put on A" "$T/m2" oa call model.model.put --place "$PLACE" "$(fill "$M1_MODEL_ROW" MODEL "$M1_MODEL_ID")" || return 1
  ask "model.offer.put on A" "$T/m3" oa call model.offer.put --place "$PLACE" "$(fill "$M1_OFFER" MODEL "$M1_MODEL_ID")" || return 1
  ask "setting.set of model.roles on A" "$T/m4" oa call setting.set "$M1_ROLES_SET" || return 1
  ask "model.here.report on A" "$T/m5" oa call model.here.report --place "$PLACE" 'null' || return 1
  a_note "Orchard" "the pear tree was pruned in february and set fruit in may" || return 1
  # an awaited send: the call is answered "held", the request leaves at the host's next turn and the Gate runs the act again
  # with the model's answer. The end of a held call is read by telling the SAME call again (the same name, arguments and
  # place: a retry with the same id is the same act), until it is done or the call's own time has passed.
  local pass; pass=$(fill "$M1_PASS" ROW "$(entity_key "$NOTE")")
  local name; name="m1-pass-$(basename "$T")"
  local secs=${M1_MODEL_SECS:-600} ends; ends=$(( $(date +%s) + secs ))
  M1_CALL_SECS=$secs ask "dreamer.pass on A" "$T/dp" oa call dreamer.pass --place "$PLACE" --call "$name" "$pass" || return 1
  while grep -q '"answer":"held"' "$T/dp"; do
    [ "$(date +%s)" -lt "$ends" ] \
      || { WHY="dreamer.pass on A is still held $secs s after it was told (its request left for $M1_MODEL_SERVER at the host's next turn; the same call told again answers held)"; return 1; }
    sleep 1
    M1_CALL_SECS=$secs ask "dreamer.pass on A, the same call told again" "$T/dp" oa call dreamer.pass --place "$PLACE" --call "$name" "$pass" || return 1
  done
  local dn; dn=$(unwrap < "$T/dp" > "$T/dp.json" && jget "$T/dp.json" note) || { WHY="dreamer.pass answered no note: $(first "$T/dp")"; return 1; }
  ask "memory.read_row of the Dreamer's note on A" "$T/dr" oa call memory.read_row --place "$PLACE" "$(entity_key "$dn")" || return 1
  grep -q 'dreamer.note' "$T/dr" || { WHY="the Dreamer's row is no dreamer.note: $(first "$T/dr")"; return 1; }
  # a stand-in that keeps what it saw (stand_in_model.py <port> <seen file>, named here by M1_MODEL_SEEN) saw one request
  local posts=""
  if [ -n "${M1_MODEL_SEEN:-}" ]; then
    posts=$(grep -c . "$M1_MODEL_SEEN" 2>/dev/null); posts=${posts:-0}
    [ "$posts" = 1 ] || { WHY="the model server at $M1_MODEL_SERVER saw $posts requests for one pass, not one ($M1_MODEL_SEEN)"; return 1; }
    posts="; the server saw exactly one POST"
  fi
  WHY="dreamer.pass was held, the same call told again answered done, and its dreamer.note $dn was read; $M1_MODEL_ID at $M1_MODEL_SERVER was asked once$posts"
}

# ---- STEP 6: the encryption policy stated, and one seal and one open under it (design (e)6; row policy-seal)
step6() {
  need_a || return 1
  ask "setting.read of vault.crypto_policy on A" "$T/pr" oa call setting.read "$M1_POLICY_READ" || return 1
  local policy; policy=$(unwrap < "$T/pr") || { WHY="setting.read of the policy answered no JSON: $(first "$T/pr")"; return 1; }
  need_pack notes && need_b || return 1
  WHY="the policy reads ($(printf '%s' "$policy" | head -c 120)) and B has joined; no seal on A to B's key and open on B is scripted yet (missing: the read of one seal and one open, row policy-seal adds it here)"
  return 1
}

# ---- STEP 8: 24 hours with a call every few minutes, on both machines: the record of tools/m1/day.sh
step8() {
  local res=$M1_DAY_DIR/result
  if [ -f "$res" ]; then
    case "$(head -1 "$res")" in
      green:*) WHY="$(head -1 "$res" | sed 's/^green: *//') (record of $(stat -c %y "$res" | cut -c1-16))"; return 0 ;;
      *) WHY="the last day run ended $(head -1 "$res" | cut -c1-240) (record of $(stat -c %y "$res" | cut -c1-16))"; return 1 ;;
    esac
  fi
  if [ -f "$M1_DAY_DIR/pid" ] && kill -0 "$(cat "$M1_DAY_DIR/pid")" 2>/dev/null; then
    WHY="the day run is at $(tail -1 "$M1_DAY_DIR/day.log" 2>/dev/null | cut -c1-160) (it began $(stat -c %y "$M1_DAY_DIR/pid" | cut -c1-16))"; return 1
  fi
  need_a && need_pack notes || return 1
  a_note "Day" "a first note of the day run" && found_on a "first" "$NOTE" 10 || return 1
  WHY="the door answers notes.create and notes.find; no day run is recorded in $M1_DAY_DIR (tools/m1/day.sh runs 24 hours once steps 1 to 7 are green: row m1-day-run)"
  return 1
}

all=0
for s in ${STEPS//,/ }; do
  WHY=""
  if "step$s"; then echo "step $s green: $WHY"; else echo "step $s red: ${WHY:-no answer}"; all=1; fi
done
exit $all
