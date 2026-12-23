#!/usr/bin/env bash
# tools/m2/step6.sh: M2's step 6 (row m2-own-seat), "one try of a builder runs on our own seat, asks a model of our own and
# acts through the Gate as the builder". It runs alone, makes its own vault on A (and B, for the note's travel) with
# tools/m1/lib.sh, prints ONE line, "step 6 green: ..." or "step 6 red: <the first answer that was not the expected one>",
# and stops its hosts. Exit 0 green, 1 red.
#   M1_PROGRAM=<oneiron> [M1_HOST_B=<ssh name>] bash tools/m2/step6.sh [--keep]
# The model is M1's step 5's: M1_MODEL_SERVER and M1_MODEL_ID (the environment, else ~/.config/oneiron/m1.env); one try at a
# time, a small prompt. THE DEADLINE of the try is the Owner's setting $M2_WRAP_KEY, stated as step 5 states the Dreamer's:
# M2_SEAT_WRAP_AFTER_MS (the environment, else m1.env) is set on the step's own vault with setting.set before the wake;
# unset, the vault's own value holds (no deadline until one is set). The value in force is read back and printed; a try
# that ends past it is red and says it came late.
# What runs, in order (each the Owner's act at his own door, except the agent's):
#   1 the packs notes, talk, model, wire_chat and agentdef; the lane's page note, and a room made by the Owner
#   2 agentdef.save of a builder's definition, agentdef.admit of one agent from it (the agent: a person of People's)
#   3 the agent's own key at the door (`key new --person <agent>`, people.enrol_key by the Owner, his one confirm
#     when it is held); the pack loop; the deadline stated; the model's rows bound to the loop's role `chat`
#   4 the task posted in the room by the Owner (talk.turn.post)
#   5 THE WAKE: the agent's own call of `loop.try` at the door (--as its key), told again while it is held: the try
#     reads the task's turn and the page note, asks the model once through model-routing, and each call of the reply's
#     program is one work of the loop's, carried through the Gate as the agent's own act; then it rests
#   6 the checks: notes.find finds the note titled $TITLE stamped with the agent as its writer, memory.read_row reads it
#     as a notes.note and memory.read_document reads its words,
#     talk.read.thread shows the agent's own turn in the task's thread, and a message of it, by the agent, says done
#     (not the task's words, nor the read's answer: M2-36); the try's answer gives the model calls;
#     the note is found on B too.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=../m1/lib.sh
. "$HERE/../m1/lib.sh"
while [ $# -gt 0 ]; do
  case "$1" in
    --keep) M1_KEEP=1; shift ;;
    *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;;
  esac
done
exec < /dev/null   # an ssh to B would read the caller's input (lib.sh's rule)
m1_config
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
T=$(mktemp -d /tmp/m2-step6.XXXXXX)
trap m1_cleanup EXIT

# ---- THE ARGUMENT TEXTS, from the Rust forms (agentdef SaveArgs and AdmitArgs, loop TryAsked).
# @X@ is replaced before the call. A row whose step is red only because one of these texts is not the real form mends it
# HERE and says so; the checks below stay as they are.
M2_WRAP_KEY=${M2_WRAP_KEY:-loop.try.wrap_after_ms}
M2_WRAP_SET='{"key":"@KEY@","place":"Vault","value":{"Int":@MS@}}'
M2_ROLES_SET='{"key":"model.roles","place":"Vault","value":{"Map":{"chat":{"List":[{"Text":"offer-own-server"}]}}}}'
M2_DEF_SAVE='{"definition":null,"after":null,"fields":{"name":"builder","description":"a builder of the Engine lane","instructions":"You are a builder of the Engine lane. You act only through the calls of the vault. Do the task you are given in the room, with as few calls as it takes, then say done in the room.","skills":[],"connectors":[],"models":["own/@MODEL@"],"voice":null,"persona_hole":null,"seat":"loop","bound":{"verbs":["memory.read","model.bind","model.generate.unkept","model.attempt.free.unkept","loop.try","notes.create","notes.find","talk.turn.post","talk.read.thread"],"places":[],"propose_only":false},"dials":[]}}'
M2_DEF_ADMIT='{"definition":"@DEF@","version":@VERSION@}'
# The Owner's own setting for his agent: its reversible work goes with no ask (a check-in mode row at the vault, about
# the class, for that person; an agent admitted from a definition holds no role, and with no role the class asks).
M2_MODE_ROW='{"Put":{"id":"@ID@","about":{"Class":"checkin.class.reversible_work"},"at":"Vault","whom":{"Person":"@AGENT@"},"mode":"NeverAsk","author":{"PolicyHolder":"@OWNER@"}}}'
# The Owner's standing yes for his agent on his own data (Grant's own-data Grant): the agent's acts in his world go.
M2_OWN_DATA='{"holder":{"id":"@AGENT@","kind":"Person"},"powers":["memory.read","model.bind","model.generate.unkept","model.attempt.free.unkept","loop.try","notes.create","talk.turn.post"],"reach":"Vault"}'
# The Owner names machine A for his agent (GR-8: an agent's Grant counts on a machine only where it is named for it).
M2_NAME_AGENT='{"agent":"@AGENT@","machine":"@MACHINE@","moved_from":null}'
# The Owner adds his agent to the room, from now on (the task is posted after it)
M2_ROOM_ADD='{"room":"@ROOM@","who":"@AGENT@","history":"FromNow","role":null}'
M2_TRY='{"room":"@ROOM@","turn":"@TURN@","rows":[@ROW@,@PAGE@]}'
PAGE_TEXT="The Engine lane's page. A builder takes the next row of the table, builds it until its done command prints what it should, runs the tests of what it touched and hands it in. It acts through the vault's calls as itself."
STAMP=$(date +%s)
TITLE="seat-$STAMP"
SAYS="the seat of our own ran this try"
TASK="write a note titled $TITLE that says $SAYS, then say done"

need_packs() { local p; for p in "$@"; do need_pack "$p" || return 1; done; }
# answer_of <file>: the call's answer word (done, held, ...)
answer_of() { jget "$1" answer; }

step6() {
  need_a || return 1
  [ -n "$M1_MODEL_SERVER" ] && [ -n "$M1_MODEL_ID" ] \
    || { WHY="no model server of our own is named: M1_MODEL_SERVER (host:port) and M1_MODEL_ID are not set (nor in $M1_CONF_FILE)"; return 1; }
  need_packs notes talk model wire_chat agentdef || return 1

  # -- the lane's page note, and the room
  a_note "PAGE" "$PAGE_TEXT" || return 1; local page=$NOTE
  ask "scope.make_room on A" "$T/rm" oa call scope.make_room --place "$PLACE" "$M1_MAKE_ROOM" || return 1
  local room; room=$(room_made "$T/rm") || { WHY="scope.make_room on A made no room: $(first "$T/rm")"; return 1; }

  # -- the builder's definition saved, and one agent made from it
  ask "agentdef.save of a builder's definition on A" "$T/ds" oa call agentdef.save --place "$PLACE" "$(fill "$M2_DEF_SAVE" MODEL "$M1_MODEL_ID")" || return 1
  [ "$(answer_of "$T/ds")" = done ] || { WHY="agentdef.save on A did not answer done: $(first "$T/ds")"; return 1; }
  local def ver; unwrap < "$T/ds" > "$T/ds.json"
  def=$(jget "$T/ds.json" definition) && ver=$(jget "$T/ds.json" version) || { WHY="agentdef.save answered no version made: $(first "$T/ds")"; return 1; }
  ask "agentdef.admit of one agent from the builder's definition on A" "$T/da" oa call agentdef.admit --place "$PLACE" "$(fill "$M2_DEF_ADMIT" DEF "$def" VERSION "$ver")" || return 1
  [ "$(answer_of "$T/da")" = done ] || { WHY="agentdef.admit on A did not answer done: $(first "$T/da")"; return 1; }
  local agent; agent=$(unwrap < "$T/da" > "$T/da.json" && jget "$T/da.json" agent) || { WHY="agentdef.admit answered no agent: $(first "$T/da")"; return 1; }

  PROG="the builder's definition saved (agentdef ${def:0:12} v$ver) and one agent made from it (${agent:0:12})"
  # the agent's own key at A's door, enrolled by the Owner (his one confirm when the T10 guard holds it)
  ask "\`key new <folder> --person <agent>\` on A" "$T/ak" oa key new "$T/agent" --person "$agent" || return 1
  local enrol; enrol=$(jget "$T/ak" args_raw) || { WHY="\`key new --person\` on A printed no args_raw: $(first "$T/ak")"; return 1; }
  local ecall="m2-agent-enrol-$(basename "$T")"
  ask "people.enrol_key of the agent's key on A" "$T/a.enrol" oa call people.enrol_key --call "$ecall" --args-raw "$enrol" || return 1
  case "$(answer_of "$T/a.enrol")" in
    done) ;;
    held) owners_confirm "$ecall" "$enrol" > /dev/null || return 1 ;;
    *) WHY="people.enrol_key of the agent's key on A answered neither done nor held: $(first "$T/a.enrol")"; return 1 ;;
  esac
  PROG="$PROG; the agent's own key enrolled at A's door"
  local mid; mid="01$(python3 -I -c 'import secrets; print(secrets.token_hex(32))')"
  ask "checkin.write_mode_row on A (the Owner: his agent's reversible work goes with no ask)" "$T/mr" oa call checkin.write_mode_row "$(fill "$M2_MODE_ROW" ID "$mid" AGENT "$agent" OWNER "$OWNER")" || return 1
  [ "$(answer_of "$T/mr")" = done ] || { WHY="checkin.write_mode_row on A, the Owner's own act, did not answer done: $(first "$T/mr")"; return 1; }
  PROG="$PROG; the Owner's mode row for his agent written"
  ask "grant.give_own_data on A (the Owner's standing yes for his agent)" "$T/od" oa call grant.give_own_data "$(fill "$M2_OWN_DATA" AGENT "$agent")" || return 1
  [ "$(answer_of "$T/od")" = done ] || { WHY="grant.give_own_data on A, the Owner's own act, did not answer done: $(first "$T/od")"; return 1; }
  PROG="$PROG; his standing yes on his own data given to it"
  ask "machine.name_agent on A (the Owner names A for his agent)" "$T/na" oa call machine.name_agent "$(fill "$M2_NAME_AGENT" AGENT "$agent" MACHINE "$A_MACHINE")" || return 1
  [ "$(answer_of "$T/na")" = done ] || { WHY="machine.name_agent on A, the Owner's own act, did not answer done: $(first "$T/na")"; return 1; }
  PROG="$PROG; machine A named for it"
  ask "scope.add_to_room on A (the Owner adds his agent to the room)" "$T/ra" oa call scope.add_to_room --place "$PLACE" "$(fill "$M2_ROOM_ADD" ROOM "$room" AGENT "$agent")" || return 1
  [ "$(answer_of "$T/ra")" = done ] || { WHY="scope.add_to_room of the agent on A did not answer done: $(first "$T/ra")"; return 1; }
  PROG="$PROG; added to the room"
  need_packs loop || return 1

  # -- the deadline in force: the Owner's setting, stated as step 5 states the Dreamer's
  local wrap=${M2_SEAT_WRAP_AFTER_MS:-} stated="M2_SEAT_WRAP_AFTER_MS unset, the vault's own"
  if [ -z "$wrap" ] && [ -f "$M1_CONF_FILE" ]; then
    wrap=$(sed -n 's/^M2_SEAT_WRAP_AFTER_MS=//p' "$M1_CONF_FILE" | head -1 | tr -d "\"' ")
  fi
  if [ -n "$wrap" ]; then
    [[ "$wrap" =~ ^[0-9]+$ ]] || { WHY="M2_SEAT_WRAP_AFTER_MS is not a whole number of milliseconds: '$wrap'"; return 1; }
    ask "setting.set of $M2_WRAP_KEY to $wrap on A" "$T/ws" oa call setting.set "$(fill "$M2_WRAP_SET" KEY "$M2_WRAP_KEY" MS "$wrap")" || return 1
    [ "$(answer_of "$T/ws")" = done ] || { WHY="setting.set of $M2_WRAP_KEY to $wrap on A, the Owner's own act, did not answer done: $(first "$T/ws")"; return 1; }
    stated="set by M2_SEAT_WRAP_AFTER_MS"
  fi
  ask "setting.read of $M2_WRAP_KEY on A" "$T/wr" oa call setting.read "\"$M2_WRAP_KEY\"" || return 1
  local wrap_ms; wrap_ms=$(deadline_ms "$T/wr") || { WHY="setting.read of $M2_WRAP_KEY on A gave no whole number: $(first "$T/wr")"; return 1; }
  [ -z "$wrap" ] || [ "$wrap_ms" = "$wrap" ] || { WHY="$M2_WRAP_KEY reads $wrap_ms on A after setting.set of $wrap"; return 1; }
  [ -n "$wrap_ms" ] || stated="$stated: not set, no deadline"
  local deadline="$M2_WRAP_KEY ${wrap_ms:+$wrap_ms ms }($stated)"

  # -- the model of our own, bound to the loop's role `chat` (step 5's rows)
  ask "setting.set of wire_chat.own_server on A" "$T/m0" oa call setting.set "$(fill "$M1_OWN_SERVER_SET" SERVER "$M1_MODEL_SERVER")" || return 1
  ask "model.provider.put on A" "$T/m1" oa call model.provider.put --place "$PLACE" "$(fill "$M1_PROVIDER" SERVER "$M1_MODEL_SERVER")" || return 1
  ask "model.model.put on A" "$T/m2" oa call model.model.put --place "$PLACE" "$(fill "$M1_MODEL_ROW" MODEL "$M1_MODEL_ID")" || return 1
  ask "model.offer.put on A" "$T/m3" oa call model.offer.put --place "$PLACE" "$(fill "$M1_OFFER" MODEL "$M1_MODEL_ID")" || return 1
  ask "setting.set of model.roles (chat) on A" "$T/m4" oa call setting.set "$M2_ROLES_SET" || return 1
  ask "model.here.report on A" "$T/m5" oa call model.here.report --place "$PLACE" 'null' || return 1

  # -- the task in the room, and the wake
  ask "talk.turn.post of the task on A" "$T/tk" oa call talk.turn.post --place "$PLACE" "$(fill "$M1_TURN" ROOM "$room" THREAD null HEAD null TEXT "$TASK")" || return 1
  local turn; turn=$(unwrap < "$T/tk" > "$T/tk.json" && jget "$T/tk.json" turn) || { WHY="talk.turn.post answered no turn: $(first "$T/tk")"; return 1; }
  # the turn's row, as its receipt names it, and the page note's: what the try reads
  local row; row=$(python3 -I -c '
import json, sys
d = json.load(open(sys.argv[1]))
ks = [k for k in d["receipt"]["changed"] if k["table"] == "memory.message"]
print(json.dumps(ks[0]))' "$T/tk" 2>/dev/null) || { WHY="talk.turn.post's receipt names no memory.message of the task: $(first "$T/tk")"; return 1; }
  PROG="$PROG; the task posted in the room"
  local t0 secs ends took; t0=$(date +%s)
  # with no deadline set, what ends a try is the Gate's own wait for an awaited send (600000 ms by default)
  secs=${M2_SEAT_SECS:-$(( ${wrap_ms:-600000} / 1000 + 60 ))}; ends=$(( t0 + secs ))
  # THE WAKE: the agent's own call of loop.try, told again (the same call) while it is held on the model's answer
  local args; args=$(fill "$M2_TRY" ROOM "$room" TURN "$turn" ROW "$row" PAGE "$(entity_key "$page")")
  local name="m2-try-$(basename "$T")" ok=yes
  M1_CALL_SECS=$secs ask "loop.try on A --as the agent" "$T/try" oa --as "$T/agent" call loop.try --place "$PLACE" --call "$name" "$args" || ok=no
  while [ "$ok" = yes ] && grep -q '"answer":"held"' "$T/try"; do
    [ "$(date +%s)" -lt "$ends" ] || { WHY="loop.try on A is still held $secs s after the agent told it"; ok=no; break; }
    sleep 1
    M1_CALL_SECS=$secs ask "loop.try on A --as the agent, the same call told again" "$T/try" oa --as "$T/agent" call loop.try --place "$PLACE" --call "$name" "$args" || ok=no
  done
  local asked_s=$(( $(date +%s) - t0 ))
  [ "$ok" = yes ] || { in_time "$asked_s" "$wrap_ms" || WHY="the try's answer came late: $asked_s s after the wake, past $deadline. $WHY"; return 1; }
  [ "$(answer_of "$T/try")" = done ] || { WHY="loop.try on A did not answer done: $(first "$T/try")"; return 1; }
  unwrap < "$T/try" > "$T/try.json"
  local calls model prog; calls=$(jget "$T/try.json" model_calls) || calls=0; model=$(jget "$T/try.json" model) || model="?"
  prog=$(jget "$T/try.json" calls | tr -d '[]" ' )
  [ -n "$prog" ] || { WHY="the model's reply held no call of the try's language (NOTE, SAY): loop.try answered $(first "$T/try.json") after $asked_s s"; return 1; }
  PROG="$PROG; loop.try asked $model ($calls model calls, $asked_s s) and its program is $prog"
  # the try's end: the agent's turn in the room after the task, and the note
  local turned=no found=no
  while [ "$(date +%s)" -lt "$ends" ]; do
    oa call talk.read.thread --place "$PLACE" "$(fill "$M1_THREAD" ROOM "$room" TURN "$turn")" > "$T/th" 2>&1
    python3 -I -c 'import json, re, sys; d = json.load(open(sys.argv[1])); d = d["output"] if isinstance(d, dict) and "output" in d else d; ts = (d.get("turns") or []) if isinstance(d, dict) else d; a = sys.argv[2].lower(); sys.exit(0 if any(isinstance(m, dict) and str(m.get("author") or (m.get("row") or {}).get("author") or (t.get("row") or {}).get("author") or "").lower() == a and re.search(r"\bdone\b", m.get("text") or "", re.I) for t in ts if isinstance(t, dict) for m in (t.get("messages") or [])) else 1)' "$T/th" "$agent" 2> /dev/null && turned=yes
    oa call notes.find --place "$PLACE" "$(fill "$M1_FIND" WORDS "$TITLE")" > "$T/nf" 2>&1
    grep -q "$TITLE" "$T/nf" && found=yes
    [ "$turned" = yes ] && [ "$found" = yes ] && break
    sleep 2
  done
  took=$(( $(date +%s) - t0 ))
  local late=""
  in_time "$took" "$wrap_ms" || late="the try's answer came late: it ended $took s after the wake, past $deadline. "
  if [ "$found" != yes ]; then WHY="${late}no note titled $TITLE is found by notes.find $took s after the wake (program $prog): $(first "$T/nf")"; return 1; fi
  if [ "$turned" != yes ]; then WHY="${late}the agent ${agent:0:12} has no turn saying done in the room's thread $took s after the wake ($calls model calls): $(first "$T/th")"; return 1; fi
  # the found note titled $TITLE: its id and its writer by the stamp (notes' NoteSeen)
  local note writer; read -r note writer < <(unwrap < "$T/nf" | python3 -I -c '
import json, sys
for n in json.load(sys.stdin):
    n = n.get("note", n)
    if isinstance(n, dict) and n.get("title") == sys.argv[1]: print(n["note"], n.get("writer", "")); break' "$TITLE" 2>/dev/null)
  [ -n "$note" ] || { WHY="notes.find gives no note id for $TITLE: $(first "$T/nf")"; return 1; }
  [ "${writer,,}" = "${agent,,}" ] || { WHY="the note $TITLE is stamped with the writer ${writer:0:12}, not the agent ${agent:0:12} (notes.find): $(first "$T/nf")"; return 1; }
  ask "memory.read_row of the agent's note on A" "$T/nr" oa call memory.read_row --place "$PLACE" "$(entity_key "$note")" || return 1
  grep -q 'notes.note' "$T/nr" || { WHY="the row of $TITLE is no notes.note: $(first "$T/nr")"; return 1; }
  ask "memory.read_document of the agent's note on A" "$T/nd" oa call memory.read_document --place "$PLACE" "\"$note\"" || return 1
  grep -qi "$SAYS" "$T/nd" || { WHY="the note $TITLE does not say '$SAYS' (memory.read_document): $(first "$T/nd")"; return 1; }
  [ -z "$late" ] || { WHY="$late"; return 1; }
  # -- the note travels to B
  need_b || return 1
  found_on b "$TITLE" "\"$note\"" 90 || return 1
  WHY="an agent (${agent:0:12}) made from a saved builder definition (agentdef ${def:0:12} v$ver) was woken with a task (its own loop.try at the door); the loop asked $M1_MODEL_ID at $M1_MODEL_SERVER through model-routing ($calls model calls, the model's answer $asked_s s after the wake, served by $model), ran the reply's calls through the Gate as the agent: the program ($prog) carried as the agent's own acts in $took s: the note $TITLE (${note:0:14}) exists with the agent as its writer (its stamp, notes.find; its text by memory.read_document), its own turn in the task's thread says done (talk.read.thread: a message by the agent, not the task's words), and B ($M1_HOST_B) finds the note; deadline in force $deadline, inside it [$M1_ENROL]"
}

WHY=""; PROG=""
if step6; then echo "step 6 green: $WHY"; exit 0; fi
echo "step 6 red: ${WHY:-no answer}${PROG:+ (passed before it: $PROG)}"; exit 1
