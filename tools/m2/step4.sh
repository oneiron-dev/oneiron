#!/usr/bin/env bash
# step4.sh: M2 STEP 4, "a turn starts with what the vault recalls for it and ends kept in the vault" (row m2-hooks), on two of
# our machines. Host A is the machine it runs on; host B is reached by ssh at M1_HOST_B (unset: a second host on this machine,
# and the step stays red), as in tools/m1.
#   M1_PROGRAM=<oneiron> [M1_HOST_B=<ssh name>] bash tools/m2/step4.sh [--keep]
# The Owner makes the vault on A, joins B, and makes the person of step 1 (an agent with a key of its own, the role member,
# both machines named for it; tools/m2/step1.sh), makes a room and adds the person to it. Then, with the person's key folder
# alone (`--as <folder>`), on A: a note about one thing (walnut grafting) and a note about another (kiln firing) are written;
# `hook start --query <words of the first>` prints the first note's line and not the second's; `hook end`, given Claude Code's
# Stop JSON (its transcript names what was asked and what was said), keeps the turn in the room, the person its author; a
# second `hook start` with words of the turn's new fact prints the kept turn's line. On B the same two starts print the same
# lines. Both hosts are stopped and started, and the two starts print the same lines again on A and on B. One line:
# "step 4 green: ..." or "step 4 red: <the first answer not expected>"; lines "passed: ..." come before it. --keep leaves both
# hosts' folders. Exit 0 green, 1 red, 2 usage.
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
T=$(mktemp -d /tmp/m2-step4.XXXXXX)
trap m1_cleanup EXIT

# ---- from step 1: the person, made by the Owner (tools/m2/step1.sh, make_builder)
NAME=${M2_BUILDER_NAME:-wren}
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
as_a() { ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_REPLY_VIEW=whole ONEIRON_DOOR="$T/a.seat" timeout "${M1_CALL_SECS:-60}" "$M1_PROGRAM" --as "$KA" "$@" ); }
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


# ---- the hooks
M2_ADD='{"room":"@ROOM@","who":"@PERSON@","history":"Full","role":null}'
ROOM=""
# hook_a / hook_b <out> <hook args...>: the hook as the person on that machine, its standard input the file $T/stdin
hook_a() { local out=$1; shift; as_a hook "$@" --place "$PLACE" --room "$ROOM" < "$T/stdin" > "$out" 2> "$out.err"; }
hook_b() {
  local out=$1; shift
  scp -q -o BatchMode=yes "$T/stdin" "${M1_HOST_B:+$M1_HOST_B:}$TB/stdin" 2>/dev/null || cp "$T/stdin" "$TB/stdin" 2>/dev/null
  local q; q=$(printf '%q ' "$@" --place "$PLACE" --room "$ROOM")
  on_b "cd $TB && env -i PATH=/usr/bin:/bin ONEIRON_REPLY_VIEW=whole ONEIRON_DOOR=$TB/b.seat timeout ${M1_CALL_SECS:-60} $TB/o --as $KB hook $q < $TB/stdin" > "$out" 2> "$out.err"
}
# lines <file>: the recalled lines of notes and kept turns a start printed
lines() { grep -E '^- (note|turn) ' "$1" 2>/dev/null; }

# starts <a|b> <name> <words> <secs>: `hook start --query <words>` on that machine until its lines are those of $T/want.<name>
# (when there is one), at most secs seconds; its output in $T/<side>.<name>
starts() {
  local side=$1 name=$2 words=$3 secs=$4 out=$T/$1.$2 t0; t0=$(date +%s)
  : > "$T/stdin"
  while :; do
    "hook_$side" "$out" start --query "$words"
    [ -f "$T/want.$name" ] || break
    [ "$(lines "$out")" = "$(cat "$T/want.$name")" ] && break
    [ $(( $(date +%s) - t0 )) -lt "$secs" ] \
      || { WHY="hook start --query '$words' on ${side^^} as the person printed $(lines "$out" | wc -l) recalled lines that are not the $(wc -l < "$T/want.$name") of A's first start ($(first "$out" "$out.err"))"; return 1; }
    sleep 1
  done
}

step4() {
  need_a && need_pack notes && need_pack talk && need_b || return 1
  make_builder || return 1
  # the person's room: the Owner makes it and adds the person, with the room's whole history
  ask "scope.make_room on A" "$T/rm" oa call scope.make_room --place "$PLACE" "$M1_MAKE_ROOM" || return 1
  ROOM=$(room_made "$T/rm") || { WHY="scope.make_room on A did not answer done with a room: $(first "$T/rm")"; return 1; }
  ask "scope.add_to_room of the person on A" "$T/add" oa call scope.add_to_room --place "$PLACE" "$(fill "$M2_ADD" ROOM "$ROOM" PERSON "$BUILDER")" || return 1
  [ "$(jget "$T/add" answer)" = done ] || { WHY="scope.add_to_room of the person on A did not answer done: $(first "$T/add")"; return 1; }
  # two notes, as the person, about two things
  writes a "Walnut grafting" "the walnut grafting is done in early spring with a whip and tongue cut on the rootstock" || return 1; local n1; n1=$(strip "$NOTE")
  writes a "Kiln firing" "the kiln is fired to cone six for the stoneware glaze and cooled for a whole day" || return 1; local n2; n2=$(strip "$NOTE")
  # the first start: words of the first note recall it, and not the second
  starts a first "how is the walnut grafting cut" 1 || return 1
  grep -q "^- note $n1:" "$T/a.first" || { WHY="hook start with words of the first note on A did not print its line (note $n1): $(first "$T/a.first" "$T/a.first.err")"; return 1; }
  grep -q "^- note $n2:" "$T/a.first" && { WHY="hook start with words of the first note on A printed the second note's line too (note $n2): $(first "$T/a.first")"; return 1; }
  lines "$T/a.first" > "$T/want.first"
  passed "hook start on A as the person recalled the walnut note ${n1:0:12} and not the kiln note ${n2:0:12}"
  # the end: Claude Code's Stop JSON, its transcript naming what was asked and the new fact said
  python3 -I -c '
import json, sys
t = sys.argv[1] + "/transcript.jsonl"
with open(t, "w") as f:
    for e in [{"type": "user", "message": {"content": "where do the grafted walnut trees go"}},
              {"type": "assistant", "message": {"content": [{"type": "text", "text": "they go on the north terrace beside the quince hedge"}]}}]:
        f.write(json.dumps(e) + "\n")
print(json.dumps({"session_id": "s4", "transcript_path": t, "hook_event_name": "Stop", "stop_hook_active": False}))' "$T" > "$T/stdin"
  hook_a "$T/a.end" end || { WHY="hook end on A gave exit $?: $(first "$T/a.end.err" "$T/a.end")"; return 1; }
  local turn; turn=$(sed -n 's/^kept turn \([0-9a-f]*\) in room .*/\1/p' "$T/a.end")
  [ -n "$turn" ] || { WHY="hook end on A as the person kept no turn: $(first "$T/a.end.err" "$T/a.end")"; return 1; }
  as_a call talk.read.room --place "$PLACE" "{\"room\":\"$ROOM\",\"after\":null,\"rows\":null}" > "$T/a.room" 2> "$T/a.room.err"
  python3 -I -c '
import json, sys
d = json.load(open(sys.argv[1]))["output"]
t = [x for x in d["turns"] if x["turn"] == sys.argv[2]]
ok = len(t) == 1 and t[0]["row"]["author"] == sys.argv[3] and "quince hedge" in " ".join(m["text"] or "" for m in t[0]["messages"])
sys.exit(0 if ok else 1)' "$T/a.room" "$turn" "$BUILDER" 2>/dev/null \
    || { WHY="talk.read.room on A does not give the kept turn $turn in the person's room with the person as its author and the new fact in its text: $(first "$T/a.room.err" "$T/a.room")"; return 1; }
  passed "hook end on A kept the turn ${turn:0:12} (what was asked and said, from Claude Code's Stop JSON) in the room ${ROOM:0:12}, its author the person"
  # the second start: words of the new fact recall the kept turn
  starts a second "the quince hedge terrace" 1 || return 1
  grep -q "^- turn $turn in room $ROOM" "$T/a.second" || { WHY="hook start with words of the kept turn's fact on A did not print the kept turn's line (turn $turn): $(first "$T/a.second" "$T/a.second.err")"; return 1; }
  lines "$T/a.second" > "$T/want.second"
  passed "the next hook start on A recalled the kept turn ${turn:0:12}"
  # what A recalls now for the first words too (the kept turn names the walnut trees): B must recall the same
  rm -f "$T/want.first"; starts a first "how is the walnut grafting cut" 1 || return 1
  grep -q "^- note $n1:" "$T/a.first" || { WHY="hook start with words of the first note on A, after the end, no longer printed its line (note $n1): $(first "$T/a.first" "$T/a.first.err")"; return 1; }
  lines "$T/a.first" > "$T/want.first"
  # B: the same starts print the same lines
  starts b first "how is the walnut grafting cut" 90 || return 1
  starts b second "the quince hedge terrace" 90 || return 1
  # B's hook start opens the person's turn in the room after the turns A wrote: it prints no refusal (row talk-head-on-b)
  cat "$T/b.first.err" "$T/b.second.err" 2>/dev/null | grep -E 'the turn is not opened in the room|talk\.[a-z_]+' > "$T/b.refused" \
    && { WHY="hook start on B as the person printed a refusal: $(first "$T/b.refused")"; return 1; }
  passed "on B the same two starts printed the same lines"
  passed "on B each start opened its turn in the room with no refusal"
  # both hosts stopped and started
  stop_a; stop_b
  start_a --peer "$B_MACHINE=$(peer_door_of_b)" || return 1
  start_b --peer "$A_MACHINE=$(peer_door_of_a)" || return 1
  local s; for s in a b; do
    starts "$s" first "how is the walnut grafting cut" 60 || return 1
    starts "$s" second "the quince hedge terrace" 60 || return 1
  done
  passed "after both hosts were stopped and started, the two starts printed the same lines on A and on B"
  if [ -z "$M1_HOST_B" ]; then
    WHY="the hooks worked on two hosts ON THIS MACHINE; no second machine: M1_HOST_B is not set (nor in $M1_CONF_FILE)"; return 1
  fi
  WHY="as the person, the start command recalled the matching note and not the other, the end command kept the turn in the person's room, the next start recalled the kept turn, B recalled the same lines, and all of it was read back after a stop and a start (person ${BUILDER:0:12}, room ${ROOM:0:12}, notes ${n1:0:12} recalled and ${n2:0:12} not, turn ${turn:0:12}; B is $M1_HOST_B)"
}

WHY=""
if step4; then echo "step 4 green: $WHY"; exit 0; else echo "step 4 red: ${WHY:-no answer}"; exit 1; fi
