#!/usr/bin/env bash
# turn_sessions.sh: ONE SEAT'S TWO HARNESS SESSIONS DO NOT JOIN EACH OTHER'S TURN (finding 1 of the batch read of M2:
# several seats at once, turn and resumption).
#   [M1_PROGRAM=<oneiron>] bash tools/m2/turn_sessions.sh [--keep]
# With no M1_PROGRAM, the program of this tree is built as tools/m2/idle.sh builds it. Its OWN vault on this machine
# (tools/m1/lib.sh), its host started with the seats' side of the door (tools/m2/seat.sh); it touches no trial vault.
# The Owner makes a person with a key of its own (an agent, the role member, its machine named for it, its key
# enrolled) and a room, and adds the person. Then, as the person, with its key folder and the seats' door alone:
#   hook start --query ASK_A   (session 1 opens a turn, Incomplete)
#   hook start --query ASK_B   (session 2 opens a turn of its own, Incomplete)
#   the end of session 1 ('asked: ASK_A' / 'done and said: SAID_A')
#   the end of session 2 ('asked: ASK_B' / 'done and said: SAID_B')
# and the room is read back as the person. The check: the turn whose first message (the start's recall) names ASK_A
# carries SAID_A and no word of SAID_B, and the turn whose first message names ASK_B carries SAID_B and no word of
# SAID_A -- each end goes on with the turn its own start opened (docs/ops/attach.md: "It goes on with the turn the
# person's last start opened and completes it").
# One line: "turn sessions: green (...)" or "turn sessions: red (<the first answer not expected>)"; lines "passed: ..."
# come before it. --keep leaves the host's folder. Exit 0 green, 1 red, 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
# shellcheck source=../m1/lib.sh
. "$ROOT/tools/m1/lib.sh"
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
T=$(mktemp -d /tmp/m2-turn-sessions.XXXXXX)
trap m1_cleanup EXIT

# what `hook start` writes first in the turn it opens (hosts/node/src/hook.rs, OPENED)
M2_OPENED="turn started with the vault's recall"
# the two sessions' words
ASK_A="read page 3 of the receipt scan and keep each line with its confidence"
SAID_A="page 3 read: 41 lines kept, 3 under 0.6"
ASK_B="compare the totals line of page 4 with the sum of its items"
SAID_B="the totals of page 4 differ by 120 yen"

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

# ---- the person, made by the Owner (as tools/m2/turn_end.sh makes it)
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
  local call; call="m2-turn-sessions-enrol-$(basename "$T")"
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
# start_recall <name> <asks>: `hook start` of the person; nothing on its standard error
start_recall() {
  as_lead hook start --query "$2" --place "$PLACE" --room "$ROOM" > "$T/$1.start" 2> "$T/$1.start.err"
  [ ! -s "$T/$1.start.err" ] || { WHY="hook start of $1 said: $(first "$T/$1.start.err")"; return 1; }
}
# end_turn <name> <asks> <said>: `hook end` of the person; KEPT, the turn it says it kept
KEPT=""
end_turn() {
  printf 'asked: %s\ndone and said: %s\n' "$2" "$3" | as_lead hook end --place "$PLACE" --room "$ROOM" > "$T/$1.end" 2> "$T/$1.end.err"
  [ ! -s "$T/$1.end.err" ] || { WHY="hook end of $1 said: $(first "$T/$1.end.err")"; return 1; }
  KEPT=$(sed -n 's/^kept turn \([^ ]*\) in room .*/\1/p' "$T/$1.end" | head -1)
  [ -n "$KEPT" ] || { WHY="hook end of $1 printed no 'kept turn <id> in room': $(first "$T/$1.end")"; return 1; }
}

turn_sessions() {
  build || return 1
  need_a && need_pack notes && need_pack talk || return 1
  make_person || return 1
  local kept_a kept_b
  # session 1 opens its turn; session 2 opens its own (both stand, both Incomplete)
  start_recall 1 "$ASK_A" || return 1
  start_recall 2 "$ASK_B" || return 1
  end_turn 1 "$ASK_A" "$SAID_A" || return 1; kept_a=$KEPT
  end_turn 2 "$ASK_B" "$SAID_B" || return 1; kept_b=$KEPT
  passed "as the person at the seats' door: session 1's end kept turn ${kept_a:0:12}, session 2's end kept turn ${kept_b:0:12}"
  [ "$kept_a" != "$kept_b" ] || { WHY="both ends kept one turn ${kept_a:0:12}: the second start opened no turn of its own"; return 1; }
  ask "talk.read.room as the person" "$T/room" as_lead call talk.read.room --place "$PLACE" "{\"room\":\"$ROOM\",\"after\":null,\"rows\":null}" || return 1
  python3 -I - "$T/room" "$LEAD" "$M2_OPENED" "$ASK_A" "$SAID_A" "$ASK_B" "$SAID_B" > "$T/verdict" 2> "$T/verdict.err" <<'PY' || { WHY="read back as the person: $(cat "$T/verdict" 2>/dev/null | head -c 1200)$(first "$T/verdict.err")"; return 1; }
import json, sys
room, lead, opened, ask_a, said_a, ask_b, said_b = sys.argv[1:8]
d = json.load(open(room))
if d.get("answer") != "done":
    print("talk.read.room as the person did not answer done: " + json.dumps(d)[:300]); sys.exit(1)
flat = lambda s: " ".join((s or "").split())
turns = [t for t in d["output"]["turns"] if t["row"]["author"] == lead]
def text(t): return flat(" ".join(m.get("text") or "" for m in t["messages"]))
def first(t): return flat((t["messages"][0].get("text") or "")) if t["messages"] else ""
def show(t): return json.dumps({"turn": t["turn"][:12], "end": t["end"], "row.end": t["row"]["end"],
    "messages": [[m["row"]["order"], m["row"]["end"], (m.get("text") or "")[:220]] for m in t["messages"]]}, ensure_ascii=False)
if len(turns) != 2:
    print("the room holds %d turns of the person %s, not 2: %s" % (len(turns), lead[:12], "; ".join(show(t) for t in turns)[:900])); sys.exit(1)
turn_a = next((t for t in turns if first(t).startswith(opened) and flat(ask_a) in first(t)), None)
turn_b = next((t for t in turns if first(t).startswith(opened) and flat(ask_b) in first(t)), None)
if turn_a is None or turn_b is None:
    print("no turn starts with each session's own recall: %s" % "; ".join(show(t) for t in turns)[:900]); sys.exit(1)
if flat(said_a) not in text(turn_a):
    print("the turn session 1's start opened (asked: %s) does not carry what session 1 said: %s" % (ask_a[:40], show(turn_a))); sys.exit(1)
if flat(said_b) in text(turn_a):
    print("the turn session 1's start opened (asked: %s) carries what SESSION 2 said, so session 2's end went on with it: %s" % (ask_a[:40], show(turn_a))); sys.exit(1)
if flat(said_b) not in text(turn_b):
    print("the turn session 2's start opened (asked: %s) does not carry what session 2 said: %s" % (ask_b[:40], show(turn_b))); sys.exit(1)
if flat(said_a) in text(turn_b):
    print("the turn session 2's start opened (asked: %s) carries what SESSION 1 said, so session 1's end went on with it: %s" % (ask_b[:40], show(turn_b))); sys.exit(1)
print("each session's end went on with the turn its own start opened: session 1 %s carries only what it said, session 2 %s only what it said" % (turn_a["turn"][:12], turn_b["turn"][:12]))
PY
  WHY=$(cat "$T/verdict")
  passed "read back as the person: $WHY"
}

WHY=""
if turn_sessions; then echo "turn sessions: green ($WHY)"; exit 0; else echo "turn sessions: red (${WHY:-no answer})"; exit 1; fi
