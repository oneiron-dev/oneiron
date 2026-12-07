#!/usr/bin/env bash
# turn_session.sh: TWO SESSIONS UNDER ONE KEY EACH KEEP THEIR OWN TURN (row turn-own-session; M2-05 of the batch read of M2:
# overlapping sessions under one key closed each other's turns, the end took the person's newest open turn).
#   [M1_PROGRAM=<oneiron>] bash tools/m2/turn_session.sh [--keep]
# With no M1_PROGRAM, the program of this tree is built once (as tools/m2/idle.sh builds it). Each part runs in its OWN vault
# on this machine (tools/m1/lib.sh), its host started with the seats' side of the door (tools/m2/seat.sh); it touches no
# trial vault and no standing vault.
# 1. The booked check of the batch read, copied unchanged: tools/m2/turn_sessions.sh (no session id; start 1, start 2,
#    end 1, end 2; each end goes on with the turn its own start opened). It must print "turn sessions: green".
# 2. In a vault of this script, the Owner makes a person with a key of its own and a room; then, as the person, with its
#    key folder and the seats' door alone, in that room:
#    a. no session id, the other order: start 1, start 2, end 2, end 1 (a company's loop: --query, then 'asked: ...').
#    b. Claude Code's session ids (UserPromptSubmit JSON on the start's standard input, Stop JSON with a transcript on the
#       end's), BOTH sessions asking the SAME words, so only the session tells them apart: start 1, start 2, end 1, end 2.
#    c. the same with the other order: start 1, start 2, end 2, end 1.
#    d. a session that opened no turn ends (Stop JSON of session S9) while session S5's turn (--session) stands open: the
#       end closes none, says so by S9's name on the standard error, and keeps a turn of its own; S5's turn stays open and
#       holds nothing of S9's; then S5's end closes its own turn.
#    Read back as the person (talk.read.room): each turn a start opened is the turn its own session's end said it kept,
#    Complete, carrying what its own session said and no word of what the other said; d's foreign end is a turn of its own.
#    Every start and every end of a to c says nothing on its standard error.
# One line: "turn_session: green (...)" or "turn_session: red (<the first answer not expected>)"; lines "passed: ..." come
# before it. --keep leaves the host's folder. Exit 0 green, 1 red, 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
# shellcheck source=../m1/lib.sh
. "$ROOT/tools/m1/lib.sh"
# shellcheck source=seat.sh
. "$HERE/seat.sh"
KEEP=""
while [ $# -gt 0 ]; do
  case "$1" in
    --keep) M1_KEEP=1; KEEP=--keep; shift ;;
    *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;;
  esac
done
exec < /dev/null
m1_config
M1_HOST_B=""
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
T=$(mktemp -d /tmp/m2-turn-session.XXXXXX)
trap m1_cleanup EXIT

# what `hook start` writes first in the turn it opens, and the line that binds it to its session (hosts/node/src/hook.rs)
M2_OPENED="turn started with the vault's recall"
M2_SESSION="session: "
# a: two asks, no session id
ASK_A1="read page 7 of the invoice scan and keep each line with its confidence"
SAID_A1="page 7 read: 28 lines kept, 2 under 0.6"
ASK_A2="check the tax line of page 8 against ten percent of the subtotal"
SAID_A2="the tax of page 8 is 80 yen short"
# b and c: one ask, two sessions each
ASK_BC="find the stamps that cover text on page 9"
SAID_B1="session b1: two stamps cover the date line"
SAID_B2="session b2: one stamp covers the total"
SAID_C1="session c1: the stamp on the left hides the seller's name"
SAID_C2="session c2: no stamp covers any item line"
# d: an open turn of S5, and an end of S9, which opened none
ASK_D="list the handwritten notes in the margin of page 10"
SAID_D5="session d5: three notes in the left margin"
SAID_D9="session d9: this session never started a turn here"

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

# ---- the person, made by the Owner (as tools/m2/turn_sessions.sh makes it)
M2_INVITE='{"kind":"Agent","label":"lead","lasts":86400000,"by_link":false,"asks_account":false}'
M2_ACCEPT='{"invitation":"@INVITATION@"}'
M2_ROLE='{"holder":{"kind":"Person","id":"@PERSON@"},"role":"member","reach":"Vault"}'
M2_NAME_AGENT='{"agent":"@PERSON@","machine":"@MACHINE@","moved_from":null}'
M2_ADD='{"room":"@ROOM@","who":"@PERSON@","history":"Full","role":null}'
LEAD=""; KA=""; ROOM=""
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
  local call; call="m2-turn-session-enrol-$(basename "$T")"
  oa call people.enrol_key --call "$call" --args-raw "$enrol" > "$T/a.enrol" 2> "$T/a.enrol.err" \
    || { WHY="people.enrol_key of the person's key was refused: $(first "$T/a.enrol.err" "$T/a.enrol")"; return 1; }
  case "$(jget "$T/a.enrol" answer)" in
    done) ;;
    held) owners_confirm "$call" "$enrol" || return 1 ;;
    *) WHY="people.enrol_key of the person's key answered neither done nor held: $(first "$T/a.enrol")"; return 1 ;;
  esac
  ask "scope.make_room" "$T/rm" oa call scope.make_room --place "$PLACE" "$M1_MAKE_ROOM" || return 1
  ROOM=$(room_made "$T/rm") || { WHY="scope.make_room did not answer done with a room: $(first "$T/rm")"; return 1; }
  ask "scope.add_to_room of the person" "$T/add" oa call scope.add_to_room --place "$PLACE" "$(fill "$M2_ADD" ROOM "$ROOM" PERSON "$LEAD")" || return 1
  [ "$(jget "$T/add" answer)" = done ] || { WHY="scope.add_to_room of the person did not answer done: $(first "$T/add")"; return 1; }
  passed "the person ${LEAD:0:12}: let in, the role member, its machine named, its key enrolled, in the room ${ROOM:0:12}"
}

# as_lead <args...>: the program, in a session that holds only the person's key folder and the path of the seats' side
as_lead() { ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$T/a.seat" timeout "${M1_CALL_SECS:-60}" "$M1_PROGRAM" --as "$KA" "$@" ); }
# quiet <name> <what>: the hook <name> said nothing on its standard error
quiet() { [ ! -s "$T/$1.err" ] || { WHY="$2 said: $(first "$T/$1.err")"; return 1; }; }
# loop_start <name> <asks>: a company loop's start (--query), no session id
loop_start() { as_lead hook start --query "$2" --place "$PLACE" --room "$ROOM" > "$T/$1.start" 2> "$T/$1.start.err"; quiet "$1.start" "hook start of $1"; }
# cc_start <name> <session> <asks>: Claude Code's UserPromptSubmit JSON on the start's standard input
cc_start() {
  python3 -I -c 'import json, sys; print(json.dumps({"session_id": sys.argv[1], "prompt": sys.argv[2], "hook_event_name": "UserPromptSubmit", "cwd": "/tmp"}))' "$2" "$3" > "$T/$1.start.in"
  as_lead hook start --place "$PLACE" --room "$ROOM" < "$T/$1.start.in" > "$T/$1.start" 2> "$T/$1.start.err"; quiet "$1.start" "hook start of $1 (session $2)"
}
# kept_of <name>: the turn the end <name> says it kept
KEPT=""
kept_of() {
  KEPT=$(sed -n 's/^kept turn \([^ ]*\) in room .*/\1/p' "$T/$1.end" | head -1)
  [ -n "$KEPT" ] || { WHY="hook end of $1 printed no 'kept turn <id> in room': $(first "$T/$1.end" "$T/$1.end.err")"; return 1; }
}
# loop_end <name> <asks> <said>: a company loop's end ('asked: ...' / 'done and said: ...'), no session id
loop_end() {
  printf 'asked: %s\ndone and said: %s\n' "$2" "$3" | as_lead hook end --place "$PLACE" --room "$ROOM" > "$T/$1.end" 2> "$T/$1.end.err"
  quiet "$1.end" "hook end of $1" && kept_of "$1"
}
# cc_end <name> <session> <asks> <said>: Claude Code's Stop JSON, its transcript naming what was asked and what was said
cc_end() {
  python3 -I -c '
import json, sys
name, session, asked, said, t = sys.argv[1:6]
log = t + "/" + name + ".transcript.jsonl"
with open(log, "w") as f:
    for e in [{"type": "user", "message": {"content": asked}}, {"type": "assistant", "message": {"content": [{"type": "text", "text": said}]}}]:
        f.write(json.dumps(e) + "\n")
print(json.dumps({"session_id": session, "transcript_path": log, "hook_event_name": "Stop", "stop_hook_active": False}))' "$1" "$2" "$3" "$4" "$T" > "$T/$1.end.in"
  as_lead hook end --place "$PLACE" --room "$ROOM" < "$T/$1.end.in" > "$T/$1.end" 2> "$T/$1.end.err"
}

turn_session() {
  build || return 1
  # 1. the booked check, as written, in its own vault
  M1_PROGRAM=$M1_PROGRAM bash "$HERE/turn_sessions.sh" $KEEP > "$T/booked" 2>&1
  local booked; booked=$(grep -m1 '^turn sessions: ' "$T/booked")
  case "$booked" in
    "turn sessions: green"*) passed "the booked check tools/m2/turn_sessions.sh: ${booked:0:400}" ;;
    *) WHY="the booked check tools/m2/turn_sessions.sh: ${booked:-$(tail -c 400 "$T/booked")}"; return 1 ;;
  esac
  # 2. this script's own vault
  need_a && need_pack notes && need_pack talk || return 1
  make_person || return 1
  local s="$(basename "$T")"; local B1="cc-b1-$s" B2="cc-b2-$s" C1="cc-c1-$s" C2="cc-c2-$s" D5="loop-d5-$s" D9="cc-d9-$s"
  # a. no session id, the other order
  loop_start a1 "$ASK_A1" && loop_start a2 "$ASK_A2" || return 1
  loop_end a2 "$ASK_A2" "$SAID_A2" || return 1; local ka2=$KEPT
  loop_end a1 "$ASK_A1" "$SAID_A1" || return 1; local ka1=$KEPT
  passed "a (no session id; start 1, start 2, end 2, end 1): the ends kept ${ka2:0:12} and ${ka1:0:12}"
  # b. Claude Code's session ids, one ask for both: start 1, start 2, end 1, end 2
  cc_start b1 "$B1" "$ASK_BC" && cc_start b2 "$B2" "$ASK_BC" || return 1
  cc_end b1 "$B1" "$ASK_BC" "$SAID_B1"; quiet b1.end "hook end of b1 (session $B1)" && kept_of b1 || return 1; local kb1=$KEPT
  cc_end b2 "$B2" "$ASK_BC" "$SAID_B2"; quiet b2.end "hook end of b2 (session $B2)" && kept_of b2 || return 1; local kb2=$KEPT
  passed "b (Claude Code's session ids, one ask; start 1, start 2, end 1, end 2): the ends kept ${kb1:0:12} and ${kb2:0:12}"
  # c. the same, the other order
  cc_start c1 "$C1" "$ASK_BC" && cc_start c2 "$C2" "$ASK_BC" || return 1
  cc_end c2 "$C2" "$ASK_BC" "$SAID_C2"; quiet c2.end "hook end of c2 (session $C2)" && kept_of c2 || return 1; local kc2=$KEPT
  cc_end c1 "$C1" "$ASK_BC" "$SAID_C1"; quiet c1.end "hook end of c1 (session $C1)" && kept_of c1 || return 1; local kc1=$KEPT
  passed "c (Claude Code's session ids, one ask; start 1, start 2, end 2, end 1): the ends kept ${kc2:0:12} and ${kc1:0:12}"
  # d. an end of a session that opened no turn, while another session's turn stands open
  as_lead hook start --query "$ASK_D" --session "$D5" --place "$PLACE" --room "$ROOM" > "$T/d5.start" 2> "$T/d5.start.err"; quiet d5.start "hook start of d5 (--session $D5)" || return 1
  cc_end d9 "$D9" "$ASK_D" "$SAID_D9"; kept_of d9 || return 1; local kd9=$KEPT
  grep -q "oneiron hook: the session $D9 has no open turn of its own" "$T/d9.end.err" \
    || { WHY="hook end of session $D9, which opened no turn, did not say by its name that it has no open turn of its own: $(first "$T/d9.end.err" "$T/d9.end")"; return 1; }
  ask "talk.read.room as the person, with d5's turn open" "$T/room.d" as_lead call talk.read.room --place "$PLACE" "{\"room\":\"$ROOM\",\"after\":null,\"rows\":256}" || return 1
  printf 'asked: %s\ndone and said: %s\n' "$ASK_D" "$SAID_D5" | as_lead hook end --session "$D5" --place "$PLACE" --room "$ROOM" > "$T/d5.end" 2> "$T/d5.end.err"
  quiet d5.end "hook end of d5 (--session $D5)" && kept_of d5 || return 1; local kd5=$KEPT
  passed "d (an end of session ${D9:0:12}, which opened no turn, while ${D5:0:12}'s turn stood open): it said so by name and kept ${kd9:0:12}; ${D5:0:12}'s end kept ${kd5:0:12}"
  ask "talk.read.room as the person" "$T/room" as_lead call talk.read.room --place "$PLACE" "{\"room\":\"$ROOM\",\"after\":null,\"rows\":256}" || return 1
  python3 -I - "$T/room" "$T/room.d" "$LEAD" "$M2_OPENED" "$M2_SESSION" \
    "$ASK_A1" "$SAID_A1" "$ka1" "$ASK_A2" "$SAID_A2" "$ka2" \
    "$B1" "$SAID_B1" "$kb1" "$B2" "$SAID_B2" "$kb2" "$C1" "$SAID_C1" "$kc1" "$C2" "$SAID_C2" "$kc2" \
    "$D5" "$SAID_D5" "$kd5" "$SAID_D9" "$kd9" > "$T/verdict" 2> "$T/verdict.err" <<'PY' || { WHY="read back as the person: $(head -c 1500 "$T/verdict" 2>/dev/null)$(first "$T/verdict.err")"; return 1; }
import json, sys
a = sys.argv[1:]
room, room_d, lead, opened, session_line = a[:5]
a1, sa1, ka1, a2, sa2, ka2 = a[5:11]
b1, sb1, kb1, b2, sb2, kb2, c1, sc1, kc1, c2, sc2, kc2 = a[11:23]
d5, sd5, kd5, sd9, kd9 = a[23:28]
flat = lambda s: " ".join((s or "").split())
def turns_of(path):
    d = json.load(open(path))
    if d.get("answer") != "done": print("talk.read.room as the person did not answer done: " + json.dumps(d)[:300]); sys.exit(1)
    if d["output"].get("next_after") is not None: print("talk.read.room gave the room on more than one page of 256"); sys.exit(1)
    return [t for t in d["output"]["turns"] if t["row"]["author"] == lead]
def text(t): return flat(" ".join(m.get("text") or "" for m in t["messages"]))
def first(t): return flat((t["messages"][0].get("text") or "")) if t["messages"] else ""
def show(t): return json.dumps({"turn": t["turn"][:12], "end": t["end"], "row.end": t["row"]["end"],
    "messages": [[m["row"]["order"], m["row"]["end"], (m.get("text") or "")[:200]] for m in t["messages"]]}, ensure_ascii=False)
def opened_by(turns, label, words, session=None):
    found = [t for t in turns if first(t).startswith(opened) and (session_line + session in first(t) if session else (session_line not in first(t) and first(t).endswith("asked: " + flat(words))))]
    if len(found) != 1: print("%s: %d turns were opened by its start, not 1: %s" % (label, len(found), "; ".join(show(t) for t in found)[:900])); sys.exit(1)
    return found[0]
turns = turns_of(room)
said = {"a1": sa1, "a2": sa2, "b1": sb1, "b2": sb2, "c1": sc1, "c2": sc2, "d5": sd5, "d9": sd9}
rounds = [("a1", opened_by(turns, "a1", a1), ka1, "a2"), ("a2", opened_by(turns, "a2", a2), ka2, "a1"),
          ("b1", opened_by(turns, "b1", "", b1), kb1, "b2"), ("b2", opened_by(turns, "b2", "", b2), kb2, "b1"),
          ("c1", opened_by(turns, "c1", "", c1), kc1, "c2"), ("c2", opened_by(turns, "c2", "", c2), kc2, "c1"),
          ("d5", opened_by(turns, "d5", "", d5), kd5, "d9")]
for name, t, kept, other in rounds:
    if t["turn"] != kept: print("%s: its end kept the turn %s, not the turn %s its own start opened: %s" % (name, kept[:12], t["turn"][:12], show(t))); sys.exit(1)
    if (t["end"], t["row"]["end"]) != ("Complete", "Complete"): print("%s: its turn reads %s and its row %s, not both Complete: %s" % (name, t["end"], t["row"]["end"], show(t))); sys.exit(1)
    if flat(said[name]) not in text(t): print("%s: the turn its start opened does not carry what it said: %s" % (name, show(t))); sys.exit(1)
    if flat(said[other]) in text(t): print("%s: the turn its start opened carries what %s said: %s" % (name, other, show(t))); sys.exit(1)
    for o in said:
        if o != name and flat(said[o]) in text(t): print("%s: the turn its start opened carries what %s said: %s" % (name, o, show(t))); sys.exit(1)
# d: the end of a session that opened no turn kept a turn of its own, and closed none: d5's turn stood open, without d9's words
t9 = [t for t in turns if t["turn"] == kd9]
if len(t9) != 1 or first(t9[0]).startswith(opened) or flat(sd9) not in text(t9[0]): print("d9: the end of a session that opened no turn did not keep a turn of its own with what it said: %s" % "; ".join(show(t) for t in t9)); sys.exit(1)
before = [t for t in turns_of(room_d) if first(t).startswith(opened) and session_line + d5 in first(t)]
if len(before) != 1 or before[0]["end"] != "Incomplete" or flat(sd9) in text(before[0]): print("d5: after the end of a session that opened no turn, d5's turn is not open and its own: %s" % "; ".join(show(t) for t in before)); sys.exit(1)
print("each end went on with the turn its own session's start opened and with no other (no session id, end 2 before end 1: %s and %s; one ask in two Claude Code sessions, both orders: %s, %s, %s, %s), each Complete with only its own session's words; an end of a session that opened none closed none, said so by name and kept %s, the open turn %s staying open until its own end" % (ka2[:12], ka1[:12], kb1[:12], kb2[:12], kc2[:12], kc1[:12], kd9[:12], kd5[:12]))
PY
  WHY=$(cat "$T/verdict")
  passed "read back as the person: $WHY"
  WHY="$WHY; the booked check: green"
}

WHY=""
if turn_session; then echo "turn_session: green ($WHY)"; exit 0; else echo "turn_session: red (${WHY:-no answer})"; exit 1; fi
