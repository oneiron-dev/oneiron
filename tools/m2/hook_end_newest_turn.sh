#!/usr/bin/env bash
# hook_end_newest_turn.sh: HOOK END FINDS THE NEWEST OPEN TURN WITHOUT WALKING THE ROOM'S PAGES (row hook-end-newest-turn;
# M2-17 of the batch read of M2: the end read every page of the room, oldest first, to find even the newest open turn).
#   [M1_PROGRAM=<oneiron>] bash tools/m2/hook_end_newest_turn.sh [--keep]
# With no M1_PROGRAM, the program of this tree is built once (as tools/m2/idle.sh builds it). Each part runs in its OWN vault
# on this machine (tools/m1/lib.sh), its host started with the seats' side of the door (tools/m2/seat.sh); it touches no
# trial vault and no standing vault.
# 1. The booked check of the batch read, copied unchanged: tools/m2/hook_end_room_reads.sh (a page is one turn; the end of
#    a seven-turn room whose newest turn is the open one makes the same number of talk.read.room requests as the end of a
#    one-turn room, and that number is one). It must print "hook end room reads: green".
# 2. The end reads back as far as its own open turn and no further than the room holds: in a vault of this script, a page
#    is one turn (talk.read.room_page_max 1); as a person with a key of its own, session S1 starts a turn in a room, then
#    session S2 starts and ends two turns after it; S1's end, through a proxy that counts requests (tools/m2/door_count.py),
#    makes three talk.read.room requests (its open turn is the third newest) and goes on with S1's turn: read back as the
#    person, the room holds three turns, S1's is the turn its end kept, Complete with S1's words and none of S2's.
# One line: "hook_end_newest_turn: green (...)" or "hook_end_newest_turn: red (<the first answer not expected>)"; lines
# "passed: ..." come before it. --keep leaves the host's folder. Exit 0 green, 1 red, 2 usage.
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
T=$(mktemp -d /tmp/m2-hook-end-newest.XXXXXX)
PROXY_PID=""
cleanup() {
  [ -n "$PROXY_PID" ] && kill "$PROXY_PID" 2>/dev/null && wait "$PROXY_PID" 2>/dev/null
  m1_cleanup
}
trap cleanup EXIT

M2_OPENED="turn started with the vault's recall"
M2_SESSION="session: "
ASK_1="read page 3 of the delivery note and keep each line with its confidence"
SAID_1="session one: page 3 read, 19 lines kept"
ASK_2A="find the stamp over the total of page 4"
SAID_2A="session two: the stamp covers the total of page 4"
ASK_2B="check the date line of page 5"
SAID_2B="session two: the date of page 5 reads 7 December"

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

# ---- the person, made by the Owner (as tools/m2/hook_end_room_reads.sh makes it)
M2_INVITE='{"kind":"Agent","label":"lead","lasts":86400000,"by_link":false,"asks_account":false}'
M2_ACCEPT='{"invitation":"@INVITATION@"}'
M2_ROLE='{"holder":{"kind":"Person","id":"@PERSON@"},"role":"member","reach":"Vault"}'
M2_NAME_AGENT='{"agent":"@PERSON@","machine":"@MACHINE@","moved_from":null}'
M2_ADD='{"room":"@ROOM@","who":"@PERSON@","history":"Full","role":null}'
M2_PAGE_SET='{"key":"talk.read.room_page_max","place":"Vault","value":{"Int":1}}'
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
  local call; call="m2-hook-end-newest-enrol-$(basename "$T")"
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

# owner_settle <out> <args>: an Owner setting.set of talk.read.room_page_max, confirmed by hand when it is held
owner_settle() {
  local out=$1 args=$2 name; name="m2-hook-end-newest-page-$(basename "$T")"
  ask "setting.set of talk.read.room_page_max" "$out" oa call setting.set --call "$name" "$args" || return 1
  [ "$(jget "$out" answer)" = held ] || return 0
  local id effect
  id=$(held_ask "$out" setting.set) || { WHY="setting.set of talk.read.room_page_max was held with no receipt of its hold: $(first "$out")"; return 1; }
  ask "checkin.open_asks on A" "$T/a.asks" oa call checkin.open_asks null || return 1
  effect=$(ask_effect "$T/a.asks" "$id") || { WHY="checkin.open_asks on A does not show the ask ${id:0:12} of the held setting: $(first "$T/a.asks")"; return 1; }
  ask "checkin.answer on A" "$T/a.confirm" oa call checkin.answer "$(fill "$M1_CONFIRM" ASK "$id" EFFECT "$effect")" || return 1
  [ "$(jget "$T/a.confirm" answer)" = done ] || { WHY="checkin.answer on A did not take the Owner's yes to the ask ${id:0:12}: $(first "$T/a.confirm")"; return 1; }
  local i
  for i in $(seq 1 30); do
    ask "setting.set of talk.read.room_page_max, the same call told again" "$out" oa call setting.set --call "$name" "$args" || return 1
    [ "$(jget "$out" answer)" = done ] && return 0
    sleep 1
  done
  WHY="setting.set of talk.read.room_page_max is still held 30 s after checkin.answer took the Owner's yes: $(first "$out")"; return 1
}

# as_lead <door> <args...>: the program as the person, at the seats' door (or the proxy in front of it)
as_lead() { local door=$1; shift; ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$door" timeout "${M1_CALL_SECS:-60}" "$M1_PROGRAM" --as "$KA" "$@" ); }
start_turn() {  # <name> <session> <asks>
  as_lead "$T/a.seat" hook start --query "$3" --session "$2" --place "$PLACE" --room "$ROOM" > "$T/$1.start" 2> "$T/$1.start.err"
  [ ! -s "$T/$1.start.err" ] || { WHY="hook start of $1 said: $(first "$T/$1.start.err")"; return 1; }
}
end_turn() {  # <name> <session> <asks> <said> <door>
  printf 'asked: %s\ndone and said: %s\n' "$3" "$4" | as_lead "$5" hook end --session "$2" --place "$PLACE" --room "$ROOM" > "$T/$1.end" 2> "$T/$1.end.err"
  [ ! -s "$T/$1.end.err" ] || { WHY="hook end of $1 said: $(first "$T/$1.end.err")"; return 1; }
  KEPT=$(sed -n 's/^kept turn \([^ ]*\) in room .*/\1/p' "$T/$1.end" | head -1)
  [ -n "$KEPT" ] || { WHY="hook end of $1 printed no 'kept turn <id> in room': $(first "$T/$1.end")"; return 1; }
}
reads_of() { grep -c $'^call\ttalk.read.room$' "$1" 2>/dev/null || true; }

booked() {
  M1_PROGRAM=$M1_PROGRAM bash "$HERE/hook_end_room_reads.sh" $KEEP > "$T/booked" 2>&1
  local booked; booked=$(tail -1 "$T/booked")
  case "$booked" in
    "hook end room reads: green"*) passed "the booked check tools/m2/hook_end_room_reads.sh: ${booked:0:400}" ;;
    *) WHY="the booked check tools/m2/hook_end_room_reads.sh: ${booked:-$(tail -c 400 "$T/booked")}"; return 1 ;;
  esac
}

walk_back() {
  need_a && need_pack notes && need_pack talk || return 1
  make_person || return 1
  owner_settle "$T/page" "$M2_PAGE_SET" || return 1
  ask "setting.read of talk.read.room_page_max on A" "$T/page.read" oa call setting.read '"talk.read.room_page_max"' || return 1
  [ "$(jget "$T/page.read" value | tr -dc '0-9')" = 1 ] || { WHY="talk.read.room_page_max does not read 1 after setting.set: $(first "$T/page.read")"; return 1; }
  local s; s=$(basename "$T"); local S1="loop-one-$s" S2="loop-two-$s"
  start_turn one "$S1" "$ASK_1" || return 1
  start_turn two-a "$S2" "$ASK_2A" || return 1
  end_turn two-a "$S2" "$ASK_2A" "$SAID_2A" "$T/a.seat" || return 1
  local k2a=$KEPT
  start_turn two-b "$S2" "$ASK_2B" || return 1
  end_turn two-b "$S2" "$ASK_2B" "$SAID_2B" "$T/a.seat" || return 1
  local k2b=$KEPT
  python3 -I "$HERE/door_count.py" "$T/a.proxy" "$T/a.seat" "$T/requests" > "$T/proxy.log" 2>&1 & PROXY_PID=$!
  local i
  for i in $(seq 1 60); do [ -S "$T/a.proxy" ] && break; kill -0 "$PROXY_PID" 2>/dev/null || break; sleep 0.5; done
  [ -S "$T/a.proxy" ] || { WHY="the door proxy (tools/m2/door_count.py) did not open $T/a.proxy in 30 s: $(first "$T/proxy.log")"; return 1; }
  : > "$T/requests"
  end_turn one "$S1" "$ASK_1" "$SAID_1" "$T/a.proxy" || return 1
  local k1=$KEPT reads; reads=$(reads_of "$T/requests")
  [ "$reads" = 3 ] || { WHY="the end of session one, whose open turn is the room's third newest (a page is one turn), made $reads talk.read.room requests, not three"; return 1; }
  passed "the end of session one made $reads talk.read.room requests: back from the head to its own open turn, the third newest"
  ask "talk.read.room as the person" "$T/room" as_lead "$T/a.seat" call talk.read.room --place "$PLACE" "{\"room\":\"$ROOM\",\"after\":null,\"rows\":null}" || return 1
  # the page is one turn: read every page (oldest first) as the person
  python3 -I - "$T" "$ROOM" "$PLACE" "$M1_PROGRAM" "$KA" "$M2_OPENED" "$M2_SESSION" "$S1" "$k1" "$SAID_1" "$SAID_2A" "$SAID_2B" "$k2a" "$k2b" "${M1_CALL_SECS:-60}" <<'PY' > "$T/verdict" 2>&1 || { WHY="read back as the person: $(head -c 800 "$T/verdict")"; return 1; }
import json, os, subprocess, sys
t, room, place, program, ka, opened, session_line, s1, k1, said1, said2a, said2b, k2a, k2b, secs = sys.argv[1:16]
turns, after = [], None
for _ in range(64):
    args = json.dumps({"room": room, "after": after, "rows": None})
    out = subprocess.run([program, "--as", ka, "call", "talk.read.room", "--place", place, args], cwd=t, capture_output=True, text=True, timeout=int(secs),
                         env={"PATH": "/usr/bin:/bin", "ONEIRON_DOOR": t + "/a.seat"})
    page = json.loads(out.stdout)
    if page.get("answer") != "done": print("talk.read.room did not answer done: %s" % out.stdout[:300]); sys.exit(1)
    turns += page["output"]["turns"]
    after = page["output"].get("next_after")
    if after is None: break
flat = lambda s: " ".join((s or "").split())
text = lambda t: flat(" ".join(m.get("text") or "" for m in t["messages"]))
if len(turns) != 3: print("the room holds %d turns, not three: %s" % (len(turns), [t["turn"][:12] for t in turns])); sys.exit(1)
ones = [t for t in turns if flat(t["messages"][0].get("text") or "").startswith(opened) and (session_line + s1) in (t["messages"][0].get("text") or "")]
if len(ones) != 1 or ones[0]["turn"] != k1: print("session one's turn is not the one turn its end kept (%s): %s" % (k1[:12], [o["turn"][:12] for o in ones])); sys.exit(1)
one = ones[0]
if one["end"] != "Complete" or one["row"]["end"] != "Complete": print("session one's turn is not Complete: %s" % json.dumps(one)[:300]); sys.exit(1)
if flat(said1) not in text(one) or flat(said2a) in text(one) or flat(said2b) in text(one): print("session one's turn does not hold its own words alone: %s" % text(one)[:400]); sys.exit(1)
if sorted([k2a, k2b]) != sorted(t["turn"] for t in turns if t["turn"] != k1): print("the two turns of session two are not the room's other two"); sys.exit(1)
print("session one's turn %s, the oldest of three, is the turn its end kept, Complete with its own words alone" % k1[:12])
PY
  passed "$(tail -1 "$T/verdict")"
  WHY="${WHY:+$WHY; }an end whose open turn is two turns back read three one-turn pages and closed that turn"
}

hook_end_newest_turn() {
  build || return 1
  booked || return 1
  WHY="the booked check: green"
  walk_back || return 1
}

WHY=""
if hook_end_newest_turn; then echo "hook_end_newest_turn: green ($WHY)"; exit 0; else echo "hook_end_newest_turn: red (${WHY:-no answer})"; exit 1; fi
