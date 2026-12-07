#!/usr/bin/env bash
# turn_end.sh: A KEPT TURN READS COMPLETE ON ITS ROW AND CARRIES ITS ASKS ONCE (row hole-turn-end; ja-ocr's lead, its line of
# 08:29: one turn of the hooks read back as two messages, both carrying the whole 'asked:' text, and the turn's row said end
# Incomplete while the turn said end Complete). Host A is the machine it runs on; it needs no second host.
#   [M1_PROGRAM=<oneiron>] bash tools/m2/turn_end.sh [--keep]
# With no M1_PROGRAM, the program of this tree is built as tools/m2/idle.sh builds it. Its OWN vault on A (tools/m1/lib.sh),
# its host started with the seats' side of the door (tools/m2/seat.sh); it touches no trial vault. The Owner makes a person
# with a key of its own (an agent, the role member), a room, and adds the person. Then, as the person, with its key folder
# and the seats' door alone, three turns, each of two asks: the first `hook start --query <asks>` then `hook end` with
# Antigravity's hook JSON ({"asked", "said"}); the second the same with the company loop's line (`asked: ...` and `done and
# said: ...` as plain text); the third `hook start` alone. Read back as the person (talk.read.room): each kept turn is the
# turn its start opened, its end and its row's end are both Complete, each of its asks stands in it exactly once and what
# was said stands in it; the third turn's end and its row's end are both Incomplete. One line: "turn_end: green (...)" or
# "turn_end: red (<the first answer not expected>)"; lines "passed: ..." come before it. --keep leaves the host's folder.
# Exit 0 green, 1 red, 2 usage.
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
T=$(mktemp -d /tmp/m2-turn-end.XXXXXX)
trap m1_cleanup EXIT

# what `hook start` writes first in the turn it opens (hosts/node/src/hook.rs, OPENED)
M2_OPENED="turn started with the vault's recall"
# the three turns: two asks each, one a line; what the lead said for the two that end
ASK_1A="read page 3 of the receipt scan and keep each line with its confidence"
ASK_1B="say which kanji the reader missed on page 3"
SAID_1="page 3 read: 41 lines kept, 3 under 0.6; the reader missed 鰯 and 鱈 in the fish column"
ASK_2A="compare the totals line of page 4 with the sum of its items"
ASK_2B="write a decision note when they differ"
SAID_2="the totals of page 4 differ by 120 yen; decision written: read the totals line twice"
ASK_3A="look at page 5 for stamps over the text"
ASK_3B="list the lines a stamp covers"

# build: M1_PROGRAM, the program of this tree (as tools/m2/idle.sh builds it), when none is named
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

# ---- the person, made by the Owner (as tools/m2/hook_start_time.sh makes it)
M2_INVITE='{"kind":"Agent","label":"lead","lasts":86400000,"by_link":false,"asks_account":false}'
M2_ACCEPT='{"invitation":"@INVITATION@"}'
M2_ROLE='{"holder":{"kind":"Person","id":"@PERSON@"},"role":"member","reach":"Vault"}'
M2_NAME_AGENT='{"agent":"@PERSON@","machine":"@MACHINE@","moved_from":null}'
M2_ADD='{"room":"@ROOM@","who":"@PERSON@","history":"Full","role":null}'
LEAD=""; KA=""; ROOM=""
make_person() {
  ask "people.invite of an agent" "$T/inv" oa call people.invite "$M2_INVITE" || return 1
  local inv; inv=$(unwrap < "$T/inv" > "$T/inv.json" && jget "$T/inv.json" invitation) || { WHY="people.invite answered no invitation: $(first "$T/inv")"; return 1; }
  LEAD=$(jget "$T/inv.json" person) || { WHY="people.invite answered no person: $(first "$T/inv")"; return 1; }
  ask "people.accept of the agent's invitation" "$T/acc" oa call people.accept "$(fill "$M2_ACCEPT" INVITATION "$inv")" || return 1
  ask "grant.give_role of member to the person" "$T/role" oa call grant.give_role "$(fill "$M2_ROLE" PERSON "$LEAD")" || return 1
  [ "$(jget "$T/role" answer)" = done ] || { WHY="grant.give_role of member to the person did not answer done: $(first "$T/role")"; return 1; }
  ask "machine.name_agent of the person for this machine" "$T/named" oa call machine.name_agent "$(fill "$M2_NAME_AGENT" PERSON "$LEAD" MACHINE "$A_MACHINE")" || return 1
  [ "$(jget "$T/named" answer)" = done ] || { WHY="machine.name_agent of the person did not answer done: $(first "$T/named")"; return 1; }
  KA=$T/lead
  ask "\`key new <folder> --person <person>\`" "$T/key" oa key new "$KA" --person "$LEAD" || return 1
  local enrol; enrol=$(jget "$T/key" args_raw) || { WHY="\`key new --person\` printed no args_raw: $(first "$T/key")"; return 1; }
  local call; call="m2-turn-end-enrol-$(basename "$T")"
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
# hook_start <name> <asks>: `hook start` of the person; nothing on its standard error
hook_start() {
  as_lead hook start --query "$2" --place "$PLACE" --room "$ROOM" > "$T/$1.start" 2> "$T/$1.start.err"
  [ ! -s "$T/$1.start.err" ] || { WHY="hook start of turn $1 said: $(first "$T/$1.start.err")"; return 1; }
}
# hook_end <name>: `hook end` of the person, the turn on its standard input; KEPT, the turn it says it kept
KEPT=""
hook_end() {
  as_lead hook end --place "$PLACE" --room "$ROOM" > "$T/$1.end" 2> "$T/$1.end.err"
  [ ! -s "$T/$1.end.err" ] || { WHY="hook end of turn $1 said: $(first "$T/$1.end.err")"; return 1; }
  KEPT=$(sed -n 's/^kept turn \([^ ]*\) in room .*/\1/p' "$T/$1.end" | head -1)
  [ -n "$KEPT" ] || { WHY="hook end of turn $1 printed no 'kept turn <id> in room': $(first "$T/$1.end")"; return 1; }
}

turn_end() {
  build || return 1
  need_a && need_pack notes && need_pack talk || return 1
  make_person || return 1
  local asks1 asks2 asks3 kept1 kept2
  asks1=$(printf '%s\n%s' "$ASK_1A" "$ASK_1B"); asks2=$(printf '%s\n%s' "$ASK_2A" "$ASK_2B"); asks3=$(printf '%s\n%s' "$ASK_3A" "$ASK_3B")
  # turn 1: Antigravity's hooks (tools/m2/attach.sh, M2_ANTIGRAVITY_HOOK): the end is handed {"asked", "said"}
  hook_start 1 "$asks1" || return 1
  python3 -I -c 'import json, sys; print(json.dumps({"asked": sys.argv[1], "said": sys.argv[2]}))' "$asks1" "$SAID_1" > "$T/1.in"
  hook_end 1 < "$T/1.in" || return 1
  kept1=$KEPT
  # turn 2: the company loop's two lines (tools/m2/attach.sh): the end is handed plain text
  hook_start 2 "$asks2" || return 1
  printf 'asked: %s\ndone and said: %s\n' "$asks2" "$SAID_2" > "$T/2.in"
  hook_end 2 < "$T/2.in" || return 1
  kept2=$KEPT
  # turn 3: a start, and no end
  hook_start 3 "$asks3" || return 1
  passed "as the person at the seats' door: two turns started and ended (kept ${kept1:0:12} and ${kept2:0:12}), a third started alone"
  ask "talk.read.room as the person" "$T/room" as_lead call talk.read.room --place "$PLACE" "{\"room\":\"$ROOM\",\"after\":null,\"rows\":null}" || return 1
  python3 -I -c '
import json, sys
room, lead, opened = json.load(open(sys.argv[1])), sys.argv[2], sys.argv[3]
k1, k2, a1a, a1b, s1, a2a, a2b, s2, a3a, a3b = sys.argv[4:14]
if room.get("answer") != "done": print("talk.read.room as the person did not answer done: " + json.dumps(room)[:300]); sys.exit(1)
turns = [t for t in room["output"]["turns"] if t["row"]["author"] == lead]
flat = lambda s: " ".join((s or "").split())
def text(t): return flat(" ".join(m.get("text") or "" for m in t["messages"]))
def show(t): return json.dumps({"turn": t["turn"][:12], "end": t["end"], "row.end": t["row"]["end"], "messages": [[m["row"]["order"], m["row"]["end"], (m.get("text") or "")[:160]] for m in t["messages"]]}, ensure_ascii=False)
if len(turns) != 3: print("the room holds %d turns of the person %s, not 3: %s" % (len(turns), lead[:12], "; ".join(t["row"]["author"][:12] + " " + show(t) for t in room["output"]["turns"])[:900])); sys.exit(1)
said = []
for name, kept, asks, s in (("1 (the hook JSON)", k1, (a1a, a1b), s1), ("2 (the loop line)", k2, (a2a, a2b), s2)):
    t = next((t for t in turns if t["turn"] == kept), None)
    if t is None: print("turn %s: the turn %s that hook end kept is not in the room" % (name, kept[:12])); sys.exit(1)
    first = t["messages"][0].get("text") or "" if t["messages"] else ""
    if not first.startswith(opened) or len(t["messages"]) < 2: print("turn %s is not the turn its start opened, gone on with by its end: %s" % (name, show(t))); sys.exit(1)
    if (t["end"], t["row"]["end"]) != ("Complete", "Complete"): print("turn %s: its end reads %s and its row'"'"'s end %s, not both Complete: %s" % (name, t["end"], t["row"]["end"], show(t))); sys.exit(1)
    counts = [text(t).count(flat(a)) for a in asks]
    if counts != [1, 1]: print("turn %s: its two asks stand in it %d and %d times, not once each: %s" % (name, counts[0], counts[1], show(t))); sys.exit(1)
    if text(t).count(flat(s)) != 1: print("turn %s: what was said does not stand in it once: %s" % (name, show(t))); sys.exit(1)
    said.append("turn %s: %d messages, end and row end Complete, each ask once" % (name, len(t["messages"])))
t = next((t for t in turns if t["turn"] not in (k1, k2)), None)
if t is None or flat(a3a) not in text(t) or flat(a3b) not in text(t): print("the third turn, started alone, is not in the room with its asks: %s" % (show(t) if t else "none")); sys.exit(1)
if (t["end"], t["row"]["end"]) != ("Incomplete", "Incomplete"): print("turn 3 (no end): its end reads %s and its row'"'"'s end %s, not both Incomplete: %s" % (t["end"], t["row"]["end"], show(t))); sys.exit(1)
said.append("turn 3 (start alone): end and row end Incomplete")
print("; ".join(said))' "$T/room" "$LEAD" "$M2_OPENED" "$kept1" "$kept2" "$ASK_1A" "$ASK_1B" "$SAID_1" "$ASK_2A" "$ASK_2B" "$SAID_2" "$ASK_3A" "$ASK_3B" > "$T/verdict" 2> "$T/verdict.err" \
    || { WHY="read back as the person: $(cat "$T/verdict" 2>/dev/null | head -c 1200)$(first "$T/verdict.err")"; return 1; }
  WHY=$(cat "$T/verdict")
  passed "read back as the person: $WHY"
}

WHY=""
if turn_end; then echo "turn_end: green ($WHY)"; exit 0; else echo "turn_end: red (${WHY:-no answer})"; exit 1; fi
