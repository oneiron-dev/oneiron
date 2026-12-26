#!/usr/bin/env bash
# two_machines.sh: THE TEST OF M1 ("we can run the vault") as the commands of the door, on two of our machines. Host A is the
# machine it runs on; host B is reached by ssh at M1_HOST_B (unset: a second host on this machine, and step 2 stays red).
#   M1_PROGRAM=<oneiron or host-node> [M1_NODE=<host-node>] [M1_HOST_B=<ssh name>] bash tools/m1/two_machines.sh [--steps 2,4,5,6,7,8] [--keep]
# It prints one line per step asked, in order: "step N green: <what ran>" or "step N red: <the first answer that was not the
# expected one>", naming the missing piece when the answer shows it. Steps 1 and 3 are the grader's (m1_steps.sh runs this
# script for 2, 4, 5, 6, 7 and 8; of step 7 the grader reads back its own note and claim, and this script the conversation
# and the note written by loop.try). Each step stops at its first unexpected answer; the steps share one vault on A (and one on B).
# Where B joins, each check of the Owner's confirm of his key enrolment (lib.sh, owners_confirm) is a line "passed: ..." first;
# so are the enrolment's travel to B with its seconds (enrol_reaches_b, at most 30 s) and the room made before step 4's turn.
#   step 2  a second machine joins and rows travel both ways            step 4  a turn posted and read back with its thread
#   step 5  loop.try asks a model of our own and writes a note           step 6  the encryption policy stated, one seal, one open
#   step 7  A is stopped and started, and the thread of step 4, the note of step 5 and the policy are read back
#   step 8  the 24 hours: reads the record of tools/m1/day.sh (it runs the loop; this script never waits a day). A run under way
#           is green after one clean hour (the owner's ruling of 7 Dec 2026) and goes on to 24 h; a failed round is red; a
#           record that names no build is red
# Configuration beyond the environment: the file $M1_CONFIG (default ~/.config/oneiron/m1.env), lines NAME=value, for
# M1_HOST_B, M1_MODEL_SERVER (host:port of a chat-completions server of our own), M1_MODEL_ID and M1_DAY_DIR; step 5 reads
# M1_WRAP_AFTER_MS there too (formerly M1_DREAMER_WRAP_AFTER_MS; unset, the vault's own loop.try.wrap_after_ms holds).
# --keep leaves both hosts' folders (their paths on standard error). Exit 0 when every step asked is green, else 1; 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=lib.sh
. "$HERE/lib.sh"

STEPS=2,4,5,6,7,8
while [ $# -gt 0 ]; do
  case "$1" in
    --steps) STEPS=${2:-}; shift 2 ;;
    --keep) M1_KEEP=1; shift ;;
    *) sed -n '2,20p' "$0"; exit 2 ;;
  esac
done
for s in ${STEPS//,/ }; do case "$s" in 2|4|5|6|7|8) ;; *) echo "--steps takes 2, 4, 5, 6, 7 and 8" >&2; exit 2 ;; esac; done
# No input of its own: each ssh to B would read the caller's standard input (the grader feeds its steps to `bash -s`
# on the build host, and an ssh here ate the rest of them); `pair answer` is handed its offer by a redirect.
exec < /dev/null
m1_config
# Nothing is read from the caller's input: an ssh to B would swallow it (the grader feeds its own script to `bash -s`
# there). What a command on B is handed is redirected in at that command (`pair answer`, `open`).
exec < /dev/null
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
  WHY="B ($M1_HOST_B) joined vault $A_VAULT; the Owner's key made on B was enrolled on A [$M1_ENROL]; a note written on each machine was found by notes.find on the other"
}

# ---- STEP 4: a conversation (design (e)4): a turn posted and read back with its thread
# The Owner makes the room first, at the door: scope.make_room at the place answers the room's id, and its roster stands
# with him in it. A turn lands only in a room whose roster stands on the machine (the Gate's floor for a kept row).
step4() {
  need_a && need_pack talk || return 1
  ask "scope.make_room on A (the Owner makes the room the turns land in)" "$T/rm" oa call scope.make_room --place "$PLACE" "$M1_MAKE_ROOM" || return 1
  local room; room=$(room_made "$T/rm") || { WHY="scope.make_room on A did not answer done with a room's id whose roster row (scope.room) its receipt shows written: $(first "$T/rm")"; return 1; }
  local made="scope.make_room on A made the room ${room:0:12} at the door, the Owner's own act: its receipt shows the room's roster row (scope.room) written on A"
  echo "passed: $made"
  ask "talk.turn.post on A" "$T/t1" oa call talk.turn.post --place "$PLACE" "$(fill "$M1_TURN" ROOM "$room" THREAD null HEAD null TEXT "shall we plant the beans this week")" || return 1
  local turn; turn=$(unwrap < "$T/t1" > "$T/t1.json" && jget "$T/t1.json" turn) || { WHY="talk.turn.post answered no turn: $(first "$T/t1")"; return 1; }
  ask "talk.turn.post of a reply in the thread on A" "$T/t2" oa call talk.turn.post --place "$PLACE" "$(fill "$M1_TURN" ROOM "$room" THREAD "\"$turn\"" HEAD "\"$turn\"" TEXT "yes, after the rain on thursday")" || return 1
  ask "talk.read.thread on A" "$T/th" oa call talk.read.thread --place "$PLACE" "$(fill "$M1_THREAD" ROOM "$room" TURN "$turn")" || return 1
  grep -q "$turn" "$T/th" && grep -q "thursday" "$T/th" \
    || { WHY="talk.read.thread does not give the turn and its reply: $(first "$T/th")"; return 1; }
  S4_ROOM=$room; S4_TURN=$turn
  WHY="a turn and its reply posted (talk.turn.post) and read back with the thread (talk.read.thread) [$made]"
}
S4_ROOM=""; S4_TURN=""

# ---- STEP 5: one loop.try against a model of our own (design (e)5, MODEL-CALL-DESIGN (c) and (e))
M1_MS_SET='{"key":"@KEY@","place":"Vault","value":{"Int":@MS@}}'

# The task has one part. Give loop.try the key of that message, not the id of the enclosing turn.
task_message() { python3 -I -c '
import json, sys
d = json.load(open(sys.argv[1]))
message, = [k for k in d["receipt"]["changed"] if k["table"] == "memory.message"]
print(json.dumps(message))' "$1" 2>/dev/null; }

# Compare notes.find hits by id: the input itself matches the search, and the model can vary the title or wording.
new_note() { python3 -I -c '
import json, sys
def ids(path):
    return [hit["note"]["note"] for hit in json.load(open(path))["output"]]
before = set(ids(sys.argv[1]))
for note in ids(sys.argv[2]):
    if note not in before:
        print(note)
        break' "$1" "$2" 2>/dev/null; }

read_note_row() {  # <id> <out> <when>
  ask "memory.read_row of the carried note on A $3" "$2" oa call memory.read_row --place "$PLACE" "$(entity_key "$1")" || return 1
  [ "$(jget "$2" kind)" = notes.note ] || { WHY="memory.read_row of $1 $3 gave no notes.note: $(first "$2")"; return 1; }
}

step5() {
  need_a || return 1
  [ -n "$M1_MODEL_SERVER" ] && [ -n "$M1_MODEL_ID" ] \
    || { WHY="no model server of our own is named: M1_MODEL_SERVER (host:port) and M1_MODEL_ID are not set (nor in $M1_CONF_FILE); the Orchestrator starts one for the grader"; return 1; }
  local p; for p in notes talk model wire_chat loop; do need_pack "$p" || return 1; done
  # A place holds one room. Keep this task and its model catalogue separate from step 4's conversation.
  ask "id for the task's place on A" "$T/task.place" oa id || return 1
  local PLACE; PLACE=$(head -1 "$T/task.place")

  # The Gate's default wait for an awaited send must not cut a longer deadline short.
  local wrap=${M1_WRAP_AFTER_MS:-${M1_DREAMER_WRAP_AFTER_MS:-}} stated="the vault's own" key wrap_ms
  local keys=(loop.try.wrap_after_ms)
  if [ -n "$wrap" ]; then
    stated=M1_WRAP_AFTER_MS
    [ -n "${M1_WRAP_AFTER_MS:-}" ] || stated=M1_DREAMER_WRAP_AFTER_MS
    [[ "$wrap" =~ ^[0-9]+$ ]] || { WHY="$stated is not a whole number of milliseconds: '$wrap'"; return 1; }
    [ "$wrap" -le 600000 ] || keys+=(gate.awaited_send_wait_ms)
  fi
  for key in "${keys[@]}"; do
    if [ -n "$wrap" ]; then
      ask "setting.set of $key to $wrap on A" "$T/$key.set" oa call setting.set "$(fill "$M1_MS_SET" KEY "$key" MS "$wrap")" || return 1
      [ "$(jget "$T/$key.set" answer)" = done ] || { WHY="setting.set of $key on A did not answer done: $(first "$T/$key.set")"; return 1; }
    fi
    ask "setting.read of $key on A" "$T/$key.read" oa call setting.read "\"$key\"" || return 1
    wrap_ms=$(deadline_ms "$T/$key.read") || { WHY="setting.read of $key on A gave no whole number: $(first "$T/$key.read")"; return 1; }
    [ -z "$wrap" ] || [ "$wrap_ms" = "$wrap" ] || { WHY="$key reads $wrap_ms on A after setting.set of $wrap"; return 1; }
  done
  local deadline="${keys[0]} ${wrap_ms:+$wrap_ms ms }($stated)"
  [ "${#keys[@]}" = 1 ] || deadline+=", ${keys[1]} $wrap_ms ms"
  ask "setting.set of wire_chat.own_server on A" "$T/m0" oa call setting.set "$(fill "$M1_OWN_SERVER_SET" SERVER "$M1_MODEL_SERVER")" || return 1
  # the catalogue's rows are put in the world the try runs in: model.offers reads them there
  ask "model.provider.put on A" "$T/m1" oa call model.provider.put --place "$PLACE" "$(fill "$M1_PROVIDER" SERVER "$M1_MODEL_SERVER")" || return 1
  ask "model.model.put on A" "$T/m2" oa call model.model.put --place "$PLACE" "$(fill "$M1_MODEL_ROW" MODEL "$M1_MODEL_ID")" || return 1
  ask "model.offer.put on A" "$T/m3" oa call model.offer.put --place "$PLACE" "$(fill "$M1_OFFER" MODEL "$M1_MODEL_ID")" || return 1
  ask "setting.set of model.roles (chat) on A" "$T/m4" oa call setting.set "$M1_CHAT_ROLES_SET" || return 1
  ask "model.here.report on A" "$T/m5" oa call model.here.report --place "$PLACE" 'null' || return 1
  a_note "Orchard" "the pear tree was pruned in february and set fruit in may" || return 1
  ask "scope.make_room for the task on A" "$T/task.room" oa call scope.make_room --place "$PLACE" "$M1_MAKE_ROOM" || return 1
  local room turn message args
  room=$(room_made "$T/task.room") || { WHY="scope.make_room made no task room: $(first "$T/task.room")"; return 1; }
  local task="Summarize the Orchard note in one sentence. Write exactly two lines: NOTE Orchard-M1 | <summary> then SAY done on the next line."
  ask "talk.turn.post of the task on A" "$T/task" oa call talk.turn.post --place "$PLACE" "$(fill "$M1_TURN" ROOM "$room" THREAD null HEAD null TEXT "$task")" || return 1
  turn=$(jget "$T/task" turn) && message=$(task_message "$T/task") || { WHY="talk.turn.post gave no task turn and memory.message: $(first "$T/task")"; return 1; }
  args=$(fill "$M1_TRY" ROOM "$room" TURN "$turn" TASK "$message" NOTE "$(entity_key "$NOTE")")
  local find; find=$(fill "$M1_FIND" WORDS "Orchard-M1 pear")
  ask "notes.find before loop.try" "$T/find.before" oa call notes.find --place "$PLACE" "$find" || return 1
  jhas "$T/find.before" "$NOTE" || { WHY="notes.find did not find the Orchard input: $(first "$T/find.before")"; return 1; }

  # One request at a time. Count only this try's seconds, not time in the queue for the server.
  local name="m1-try-$(basename "$T")" held=no ok=no
  local secs=${M1_MODEL_SECS:-600} t0 ends took
  [ -n "${M1_MODEL_SECS:-}" ] || [ "$secs" -gt $(( wrap_ms / 1000 + 60 )) ] || secs=$(( wrap_ms / 1000 + 60 ))
  exec 6>> "${M1_MODEL_LOCK:-/tmp/oneiron-m1-model.lock}" && flock 6 || { WHY="cannot lock the model server for loop.try"; return 1; }
  t0=$(date +%s); ends=$(( t0 + secs ))
  # Telling the same call again reads its end without issuing another model request.
  while M1_CALL_SECS=$secs ask "loop.try on A" "$T/try" oa call loop.try --place "$PLACE" --call "$name" "$args"; do
    case "$(jget "$T/try" answer)" in
      held) held=yes ;;
      done) if [ "$held" = yes ]; then ok=yes; else WHY="loop.try answered done without a hold"; fi; break ;;
      *) WHY="loop.try answered neither held nor done: $(first "$T/try")"; break ;;
    esac
    [ "$(date +%s)" -lt "$ends" ] || { WHY="loop.try on A is still held after $secs s"; break; }
    sleep 1
  done
  took=$(( $(date +%s) - t0 ))
  flock -u 6; exec 6>&-
  in_time "$took" "$wrap_ms" || { WHY="loop.try ended after $took s, past $deadline. $WHY"; return 1; }
  [ "$ok" = yes ] || return 1
  [ "$(jget "$T/try" model_calls)" = 1 ] && jhas "$T/try" '"notes.create"' \
    || { WHY="loop.try did not report one model call and a notes.create: $(first "$T/try")"; return 1; }

  local posts requests="server requests not counted (M1_MODEL_SEEN unset)"
  if [ -n "${M1_MODEL_SEEN:-}" ]; then
    posts=$(grep -c . "$M1_MODEL_SEEN" 2>/dev/null)
    [ "$posts" = 1 ] && grep -Fxq '/v1/chat/completions' "$M1_MODEL_SEEN" \
      || { WHY="expected exactly one POST /v1/chat/completions, saw ${posts:-0} requests: $(first "$M1_MODEL_SEEN")"; return 1; }
    requests="exactly one POST /v1/chat/completions ($M1_MODEL_SEEN)"
  fi

  # Done means the program was enqueued. Wait for its carried notes.create to commit.
  local note
  while :; do
    ask "notes.find after loop.try" "$T/find.after" oa call notes.find --place "$PLACE" "$find" || return 1
    note=$(new_note "$T/find.before" "$T/find.after") || { WHY="cannot read notes.find hits: $(first "$T/find.after")"; return 1; }
    [ -n "$note" ] && break
    [ "$(date +%s)" -lt "$ends" ] || { WHY="notes.find found no new Orchard note within $secs s of loop.try: $(first "$T/find.after")"; return 1; }
    sleep 1
  done
  read_note_row "$note" "$T/nr" "after loop.try" || return 1
  ask "memory.read_document of the carried note on A" "$T/nd" oa call memory.read_document --place "$PLACE" "\"$note\"" || return 1
  [[ "$(jget "$T/nd" output)" =~ [^[:space:]] ]] || { WHY="memory.read_document gave no text for notes.note $note: $(first "$T/nd")"; return 1; }
  S5_PLACE=$PLACE; S5_NOTE=$note
  if [ -n "$wrap_ms" ]; then deadline="inside $deadline"; else deadline="no deadline: $deadline"; fi
  WHY="loop.try was held, the same call answered done in $took s, $deadline; chat offer-own-server: $M1_MODEL_ID at $M1_MODEL_SERVER, one model call, $requests; notes.create persisted notes.note $S5_NOTE (notes.find, memory.read_row and non-empty memory.read_document)"
}
S5_PLACE=""; S5_NOTE=""

# ---- STEP 6: the encryption policy stated, and one seal and one open under it (design (e)6; row policy-seal)
# The Owner states the policy at its next revision (setting.set), a claim written on A is sealed at A's door to the
# receiving key B states in the vault (`seal`), and B opens the capsule with its own key at its door (`open`): the
# words of the claim come back on B. The capsule is carried by this script; A's own key does not open it.
step6() {
  need_a || return 1
  ask "setting.read of vault.crypto_policy on A" "$T/pr" oa call setting.read "$M1_POLICY_READ" || return 1
  need_pack notes && need_b || return 1
  local next revision
  next=$(next_policy "$T/pr" 2> "$T/pr.rev") && revision=$(cat "$T/pr.rev") \
    || { WHY="setting.read of the policy gave no policy to state the next revision of: $(first "$T/pr")"; return 1; }
  ask "setting.set of vault.crypto_policy at revision $revision on A" "$T/ps" oa call setting.set "$(fill "$M1_POLICY_SET" VALUE "$next")" || return 1
  grep -q '"held"' "$T/ps" && { WHY="setting.set of the policy on A was held: the Owner's own act at his own door: $(first "$T/ps")"; return 1; }
  ask "setting.read of the stated policy on A" "$T/pr2" oa call setting.read "$M1_POLICY_READ" || return 1
  grep -q "\"revision\":{\"Int\":$revision}" <(tr -d ' \n' < "$T/pr2") || { WHY="the policy read after setting.set is not revision $revision: $(first "$T/pr2")"; return 1; }
  a_note "Orchard" "the medlar by the shed is picked after the first frost" || return 1
  ask "memory.state_claim on A" "$T/sc" oa call memory.state_claim --place "$PLACE" "$(fill "$M1_CLAIM" NOTE "$NOTE" VALUE "medlar")" || return 1
  local row; row=$(unwrap < "$T/sc") || { WHY="memory.state_claim on A answered no row's key: $(first "$T/sc")"; return 1; }
  ask "\`seal <B's machine> <the claim>\` on A" "$T/seal" oa seal "$B_MACHINE" "$row" || return 1
  local epoch; epoch=$(jget "$T/seal" epoch)
  [ "$epoch" = "$revision" ] || { WHY="the seal on A is not under the stated revision $revision: $(first "$T/seal")"; return 1; }
  if oa open < "$T/seal" > "$T/aopen" 2> "$T/aopen.err"; then WHY="A's own key opened the capsule sealed to B's: $(first "$T/aopen")"; return 1; fi
  local i; for i in $(seq 1 90); do   # B opens once the stated policy has reached it (the capsule's point is read there)
    ob open < "$T/seal" > "$T/bopen" 2> "$T/bopen.err" && grep -q medlar "$T/bopen" && break
    sleep 1
  done
  grep -q medlar "$T/bopen" || { WHY="\`open\` on $(b_where) of the capsule A sealed to it does not give the claim in 90 s: $(first "$T/bopen.err" "$T/bopen")"; return 1; }
  if [ -z "$M1_HOST_B" ]; then
    WHY="the policy stated at revision $revision, one seal and one open between two hosts ON THIS MACHINE (a claim on A sealed to B's key opened on B, and not with A's key); no second machine: M1_HOST_B is not set (nor in $M1_CONF_FILE)"
    return 1
  fi
  WHY="the Owner stated vault.crypto_policy at revision $revision (setting.set, read back); a claim on A sealed to B's key ($M1_HOST_B, machine ${B_MACHINE:0:12}, epoch $epoch, $(( $(jget "$T/seal" sealed | wc -c) / 2 )) bytes) opened on B to its words, and not with A's key ($(jget "$T/aopen" word))"
}

# ---- STEP 7, its part here (the grader's own part reads back the note and the claim of its step 3): A is stopped and started,
# and what steps 4 and 5 left in the vault is read back as it read before the stop: the thread, the carried note, and the
# policy in force with them. Asked alone, it runs steps 4 and 5 first, on the same vault; a step 4 or 5 that this run
# already saw red is not run again, and step 7 is red with that step's line.
s7_read() {  # s7_read <before|after> <when, in words>: the three reads, each kept in $T/<th|nr|pr>.<before|after>
  ask "talk.read.thread on A $2" "$T/th.$1" oa call talk.read.thread --place "$PLACE" "$(fill "$M1_THREAD" ROOM "$S4_ROOM" TURN "$S4_TURN")" || return 1
  PLACE=$S5_PLACE read_note_row "$S5_NOTE" "$T/nr.$1" "$2" || return 1
  ask "setting.read of vault.crypto_policy on A $2" "$T/pr.$1" oa call setting.read "$M1_POLICY_READ" || return 1
}
step7() {
  need_a || return 1
  if [ -z "$S4_TURN" ]; then
    [ -z "${S4_RED:-}" ] || { WHY="no conversation to read back after a restart: step 4 is red ($S4_RED)"; return 1; }
    step4 || { WHY="no conversation to read back after a restart: $WHY"; return 1; }
  fi
  if [ -z "$S5_NOTE" ]; then
    [ -z "${S5_RED:-}" ] || { WHY="no carried note to read back after a restart: step 5 is red ($S5_RED)"; return 1; }
    step5 || { WHY="no carried note to read back after a restart: $WHY"; return 1; }
  fi
  s7_read before "before the stop" || return 1
  local old=$A_PID w
  stop_a; start_a "${A_FLAGS[@]}" || return 1
  s7_read after "after the stop and the start" || return 1
  grep -q "$S4_TURN" "$T/th.after" && grep -q thursday "$T/th.after" \
    || { WHY="after a stop and a start talk.read.thread does not give the turn of step 4 and its reply: $(first "$T/th.after")"; return 1; }
  local raw; raw=$(jget "$T/nr.before" output_raw)
  [ -n "$raw" ] && [ "$raw" = "$(jget "$T/nr.after" output_raw)" ] \
    || { WHY="memory.read_row did not give identical bytes for notes.note $S5_NOTE before and after restart"; return 1; }
  local -A what=([th]="talk.read.thread of step 4's thread" [nr]="memory.read_row of the carried note" [pr]="setting.read of vault.crypto_policy")
  local was is
  for w in th nr pr; do
    was=$(unwrap < "$T/$w.before") && is=$(unwrap < "$T/$w.after") && [ -n "$was" ] && [ "$was" = "$is" ] && continue
    WHY="after a stop and a start ${what[$w]} does not give what it gave before the stop: before $(unwrap < "$T/$w.before" | head -c 200); after $(unwrap < "$T/$w.after" | head -c 200)"; return 1
  done
  WHY="A was stopped and started (process $old, then $A_PID); the thread of step 4 (talk.read.thread: the turn ${S4_TURN:0:12} and its reply), the carried row of step 5 (memory.read_row: notes.note $S5_NOTE) and the policy (setting.read) each read after the start as before the stop"
}

# ---- STEP 8: 24 hours with a call every few minutes, on both machines: the record of tools/m1/day.sh
step8() {
  local res=$M1_DAY_DIR/result h c line rec nobuild="" sha mine
  # THE BUILD: a record is evidence for a program only when it names it. day.sh writes the commit of the tree its program was
  # built from when it starts (the file `commit`, and the "up" line of its log, with the program's sha256). It is shown in
  # every line of the step, and a record that names none ("unnamed" is none) is red: no green line without its build.
  c=$(head -1 "$M1_DAY_DIR/commit" 2>/dev/null); case "$c" in unnamed*) c="" ;; esac
  [ -n "$c" ] || c=$(sed -n 's/^[-0-9]* [:0-9]* up: .*; the program of commit \([^ ]*\).*/\1/p' "$M1_DAY_DIR/day.log" 2>/dev/null | head -1)
  case "$c" in ""|unnamed*) c=""; nobuild="its record names no build (no commit in $M1_DAY_DIR/commit nor in the \"up\" line of its log), so it grades no program" ;; esac
  # whether the program of this grade is that build, where both can be read (the "up" line's sha256, M1_PROGRAM)
  sha=$(sed -n 's/^[-0-9]* [:0-9]* up: .*(sha256 \([0-9a-f]*\)).*/\1/p' "$M1_DAY_DIR/day.log" 2>/dev/null | head -1)
  if [ -n "$c" ] && [ "${#sha}" -ge 16 ] && [ -x "${M1_PROGRAM:-}" ]; then
    mine=$(sha256sum "$M1_PROGRAM" | cut -c1-${#sha})
    [ "$mine" = "$sha" ] && c="$c, sha256 $sha, the same program as this grade's" || c="$c, sha256 $sha; this grade's program is another build, sha256 $mine"
  fi
  if [ -f "$res" ]; then
    line=$(head -1 "$res"); line=${line%"; the program of commit "*}
    rec="record of $(stat -c %y "$res" | cut -c1-16)${c:+, the program of commit $c}"
    case "$line" in
      green:*)  # the day is 24 hours: a green record counts only when day.sh's line says it ran "over N h" with N of 24 or more
        h=$(sed -n 's/.* over \([0-9][0-9]*\) h .*/\1/p' <<< "$line")
        if [ -n "$nobuild" ]; then WHY="the last day run's record is green, and $nobuild: $(cut -c1-200 <<< "$line") ($rec)"; return 1; fi
        if [ -z "$h" ]; then WHY="the last day run's record is green and names no hours (no \"over N h\"), so it is not the day: $(cut -c1-200 <<< "$line") ($rec)"; return 1; fi
        if [ "$h" -lt 24 ]; then WHY="the last day run is green over $h h, and a run of $h h is not the day (24 h): $(cut -c1-200 <<< "$line") ($rec)"; return 1; fi
        WHY="$(sed 's/^green: *//' <<< "$line") ($rec)"; return 0 ;;
      *) WHY="the last day run ended $(cut -c1-240 <<< "$line") ($rec)"; return 1 ;;
    esac
  fi
  # THE OWNER'S RULING of 7 Dec 2026 ("There should be a quick test, not a super long pre-test"): a day run that is under way
  # counts green once it has run one clean hour, and the same run goes on to 24 hours as a soak. It is read from day.sh's log:
  # the "up" line (the hours, the seconds between rounds) and one line a round, "round N of M: A ok; B ok". A round that is
  # not ok on A and on B, at any hour, turns the step red with that round named; so does a run whose rounds stopped coming.
  local log=$M1_DAY_DIR/day.log began hours every at n of bad run now mins quiet need
  IFS='|' read -r began hours every < <(sed -n 's/^\([-0-9]* [:0-9]*\) up: .*; \([0-9][0-9]*\) h, a round every \([0-9][0-9]*\) s.*/\1|\2|\3/p' "$log" 2>/dev/null | head -1)
  IFS='|' read -r at n of < <(sed -n 's/^\([-0-9]* [:0-9]*\) round \([0-9][0-9]*\) of \([0-9][0-9]*\): .*/\1|\2|\3/p' "$log" 2>/dev/null | tail -1)
  bad=$(grep -E '^[-0-9]+ [:0-9]+ round [0-9]+ of [0-9]+: ' "$log" 2>/dev/null | grep -v -m1 ': A ok; B ok$' | cut -c21-220)
  if [ -f "$M1_DAY_DIR/pid" ] && kill -0 "$(cat "$M1_DAY_DIR/pid")" 2>/dev/null; then
    run="it began ${began:-$(stat -c %y "$M1_DAY_DIR/pid" | cut -c1-19)}${c:+; the program of commit $c}"
    if [ -n "$bad" ]; then WHY="the day run is under way and a round of it failed: $bad (it is at round $n of $of; $run)"; return 1; fi
    if [ -z "$n" ] || [ -z "$every" ]; then WHY="the day run is under way and no round of it is recorded yet, at: $(tail -1 "$log" 2>/dev/null | cut -c1-160) ($run)"; return 1; fi
    now=$(date +%s); mins=$(( (now - $(date -d "$began" +%s)) / 60 )); quiet=$(( now - $(date -d "$at" +%s) )); need=$(( (3599 + every) / every ))
    rec="round $n of $of, 0 failed"; run="it began ${began:0:16}, $mins min ago; its last round at ${at:11:5}${c:+; the program of commit $c}"
    if [ "$quiet" -gt $(( 2 * every )) ]; then
      WHY="the day run's rounds stopped coming: its last line is round $n of $of, $(( quiet / 60 )) min ago at a round every $every s, and its process is still there ($run)"; return 1
    fi
    if [ "$hours" -lt 24 ]; then WHY="the run under way is one of $hours h, and a run of $hours h is not the day (24 h): $rec ($run)"; return 1; fi
    if [ -n "$nobuild" ]; then WHY="the day run is under way and clean ($rec), and $nobuild ($run)"; return 1; fi
    if grep -q '^[-0-9]* [:0-9]* up: .* on this machine; ' "$log"; then WHY="the day run is under way and clean ($rec), and both of its hosts run ON THIS MACHINE (its \"up\" line names no second machine) ($run)"; return 1; fi
    if [ "$mins" -lt 60 ] || [ "$n" -lt "$need" ]; then
      WHY="the day run is under way and clean, not yet for 1 h ($rec; $need rounds and 60 min make the hour); by the owner's ruling of 7 Dec 2026 it is green at 1 h and goes on to 24 h ($run)"; return 1
    fi
    WHY="the day run is under way and clean for 1 h or more ($rec), by the owner's ruling of 7 Dec 2026 green at 1 h; it goes on to 24 h as a soak, and a round that fails turns the step red ($run)"; return 0
  fi
  if [ -n "$n" ]; then
    WHY="the day run ended early: its process is gone and it wrote no result; its last line is round $n of $of at $at${bad:+, and a round failed: $bad}${c:+ (the program of commit $c)}"; return 1
  fi
  need_a && need_pack notes || return 1
  a_note "Day" "a first note of the day run" && found_on a "first" "$NOTE" 10 || return 1
  WHY="the door answers notes.create and notes.find; no day run is recorded in $M1_DAY_DIR (tools/m1/day.sh runs 24 hours once steps 1 to 7 are green: row m1-day-run)"
  return 1
}

all=0
for s in ${STEPS//,/ }; do
  WHY=""
  if "step$s"; then echo "step $s green: $WHY"; else echo "step $s red: ${WHY:-no answer}"; all=1; declare "S${s}_RED=${WHY:-no answer}"; fi
done
exit $all
