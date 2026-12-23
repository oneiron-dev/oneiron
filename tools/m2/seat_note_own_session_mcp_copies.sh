#!/usr/bin/env bash
# seat_note_own_session_mcp_copies.sh: A NOTE'S SESSION IS KEPT IN A FILE IN ONE KEY FOLDER, SO THE TWO ORDINARY WAYS A
# BUILDER WRITES A NOTE - its harness's MCP server, and a second copy of its key folder (the kit makes one on A and one
# on B) - are not attributed at all (batch read of the team, second read; seat/session/turn/note continuity).
#   [M1_PROGRAM=<oneiron>] bash tools/m2/seat_note_own_session_mcp_copies.sh [--keep]
# The fix of TEAM-06 (row t06-note-own-session-turn) writes one sidecar file per session in the key folder on a call of
# `oneiron --as <folder> call` that carries ONEIRON_SESSION (hosts/node/src/program.rs:555 ->
# hosts/node/src/hook.rs:194 note_session_write); hook end reads that folder's files to leave another session's notes
# out (hook.rs:214 others_notes, hook.rs:823 wrote_since). But:
#   (a) the harness's MCP server (hosts/mcp/src/lib.rs) makes the same door calls and never calls note_session_write;
#       the kit's MCP config (tools/m2/attach.sh:224) has no ONEIRON_SESSION at all. Two sessions under one key whose
#       notes are written through MCP are both recorded by nobody, so the FIRST end credits both notes.
#   (b) the sidecar is local to the folder: attach.sh copies the key folder to B, and a key folder copied/re-staged
#       elsewhere is an ordinary kit input. A note written with one copy is not in the other copy's session file, so
#       each end credits the other session's note.
# Part 1 (MCP): alpha starts; alpha writes N_A by `call` (sidecar); beta starts; beta writes N_B through its MCP server
# with ONEIRON_SESSION=beta set (to show even that does not help); beta ends; alpha ends. Expected: alpha's `wrote:`
# line names N_A only; observed: N_A and N_B.
# Part 2 (two copies): a second place and room; the key folder was copied before any note; alpha2 starts on copy 1;
# beta2 starts on copy 2; alpha2 writes N_A2 on copy 1; beta2 writes N_B2 on copy 2; beta2 ends on copy 2; alpha2 ends
# on copy 1. Expected: each `wrote:` line names its own note only; observed: each names both.
# One line: "seat_note_own_session_mcp_copies: green (...)" or "...: red (<what was not expected>)".
# M2_NOTES_PART=all (the default) runs both parts; =mcp runs part 1 alone; =copies runs part 2 alone (the independent
# invocation after part 1's red): M2_NOTES_PART=copies bash tools/m2/seat_note_own_session_mcp_copies.sh
# Its own vault and host on this machine (tools/m1/lib.sh; the seats' side of the door, tools/m2/seat.sh); no trial
# vault, no standing vault, no model, no B. --keep leaves the vault's folder. Exit 0 green, 1 red, 2 usage.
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
    *) sed -n '2,23p' "$0"; exit 2 ;;
  esac
done
exec < /dev/null
m1_config
M1_HOST_B=""
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
T=$(mktemp -d /tmp/m2-seat-note-mcp.XXXXXX)
trap m1_cleanup EXIT

M2_INVITE='{"kind":"Agent","label":"lead","lasts":86400000,"by_link":false,"asks_account":false}'
M2_ACCEPT='{"invitation":"@INVITATION@"}'
M2_ROLE='{"holder":{"kind":"Person","id":"@PERSON@"},"role":"member","reach":"Vault"}'
M2_ROLE_AT='{"holder":{"kind":"Person","id":"@PERSON@"},"role":"member","reach":{"At":@PLACE@}}'
M2_NAME_AGENT='{"agent":"@PERSON@","machine":"@MACHINE@","moved_from":null}'
M2_ADD='{"room":"@ROOM@","who":"@PERSON@","history":"Full","role":null}'
M2_NOTE='{"kind":"observation","title":"@TITLE@","text":"@TEXT@","tags":[],"about":[],"overrides":{"extraction":null,"level":null,"retention":null,"archive_after_days":null},"source":"Observed","written_from":[],"origin":null}'
SEAT=""; KA=""; KB=""; ROOM=""; PLACE2=""; ROOM2=""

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

# as_at_key <session> <place> <room> <key folder> <args...>: the program with ONLY the given key folder and the seats'
# path, as a call of a harness session (the env the command line reads for its sidecar)
as_at_key() {
  local s=$1 place=$2 room=$3 key=$4; shift 4
  ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$T/a.seat" ONEIRON_AS="$key" ONEIRON_PLACE="$place" ONEIRON_ROOM="$room" ONEIRON_SESSION="$s" timeout "${M1_CALL_SECS:-60}" "$M1_PROGRAM" --as "$key" "$@" )
}
as_at() { local s=$1 place=$2 room=$3; shift 3; as_at_key "$s" "$place" "$room" "$KA" "$@"; }

make_seat() {
  ask "people.invite of an agent" "$T/inv" oa call people.invite "$M2_INVITE" || return 1
  local inv; inv=$(jget "$T/inv" invitation) || { WHY="people.invite answered no invitation: $(first "$T/inv")"; return 1; }
  SEAT=$(jget "$T/inv" person) || { WHY="people.invite answered no person: $(first "$T/inv")"; return 1; }
  ask "people.accept of the agent's invitation" "$T/acc" oa call people.accept "$(fill "$M2_ACCEPT" INVITATION "$inv")" || return 1
  [ "$(jget "$T/acc" answer)" = done ] || { WHY="people.accept did not answer done: $(first "$T/acc")"; return 1; }
  ask "grant.give_role of member to the person" "$T/role" oa call grant.give_role "$(fill "$M2_ROLE" PERSON "$SEAT")" || return 1
  [ "$(jget "$T/role" answer)" = done ] || { WHY="grant.give_role did not answer done: $(first "$T/role")"; return 1; }
  ask "machine.name_agent of the person for this machine" "$T/named" oa call machine.name_agent "$(fill "$M2_NAME_AGENT" PERSON "$SEAT" MACHINE "$A_MACHINE")" || return 1
  [ "$(jget "$T/named" answer)" = done ] || { WHY="machine.name_agent did not answer done: $(first "$T/named")"; return 1; }
  KA=$T/lead
  ask "\`key new <folder> --person <person>\`" "$T/key" oa key new "$KA" --person "$SEAT" || return 1
  KB=$T/lead-copy
  cp -a "$KA" "$KB" || { WHY="the key folder's copy (the kit's second copy) was not made"; return 1; }
  local enrol; enrol=$(jget "$T/key" args_raw) || { WHY="\`key new --person\` printed no args_raw: $(first "$T/key")"; return 1; }
  local call; call="m2-seat-note-mcp-enrol-$(basename "$T")"
  oa call people.enrol_key --call "$call" --args-raw "$enrol" > "$T/a.enrol" 2> "$T/a.enrol.err" \
    || { WHY="people.enrol_key of the person's key was refused: $(first "$T/a.enrol.err" "$T/a.enrol")"; return 1; }
  case "$(jget "$T/a.enrol" answer)" in
    done) ;;
    held) owners_confirm "$call" "$enrol" || return 1 ;;
    *) WHY="people.enrol_key answered neither done nor held: $(first "$T/a.enrol")"; return 1 ;;
  esac
  ask "scope.make_room at the vault's place" "$T/rm" oa call scope.make_room --place "$PLACE" "$M1_MAKE_ROOM" || return 1
  ROOM=$(room_made "$T/rm") || { WHY="scope.make_room did not answer done with a room: $(first "$T/rm")"; return 1; }
  ask "scope.add_to_room of the person" "$T/add" oa call scope.add_to_room --place "$PLACE" "$(fill "$M2_ADD" ROOM "$ROOM" PERSON "$SEAT")" || return 1
  [ "$(jget "$T/add" answer)" = done ] || { WHY="scope.add_to_room did not answer done: $(first "$T/add")"; return 1; }
  passed "the seat ${SEAT:0:12}: a key folder and its copy, a room at the vault's place ${PLACE:0:12}"
}

second_room() {
  ask "\`id\` (a place for the second room)" "$T/place2" oa id || return 1
  PLACE2=$(head -1 "$T/place2"); [ -n "$PLACE2" ] || { WHY="\`id\` drew no place for the second room"; return 1; }
  ask "grant.give_role of member at the second place" "$T/role2" oa call grant.give_role "$(fill "$M2_ROLE_AT" PERSON "$SEAT" PLACE "$PLACE2")" || return 1
  [ "$(jget "$T/role2" answer)" = done ] || { WHY="grant.give_role at the second place did not answer done: $(first "$T/role2")"; return 1; }
  ask "scope.make_room at the second place" "$T/rm2" oa call scope.make_room --place "$PLACE2" "$M1_MAKE_ROOM" || return 1
  ROOM2=$(room_made "$T/rm2") || { WHY="scope.make_room at the second place answered no room: $(first "$T/rm2")"; return 1; }
  ask "scope.add_to_room of the person at the second place" "$T/add2" oa call scope.add_to_room --place "$PLACE2" "$(fill "$M2_ADD" ROOM "$ROOM2" PERSON "$SEAT")" || return 1
  [ "$(jget "$T/add2" answer)" = done ] || { WHY="scope.add_to_room at the second place did not answer done: $(first "$T/add2")"; return 1; }
  passed "a second place ${PLACE2:0:12} with a room ${ROOM2:0:12} of its own"
}

hook_start_at() { as_at "$1" "$2" "$3" hook start --query "$4" --place "$2" --room "$3" > "$T/$1.start" 2> "$T/$1.start.err"; [ ! -s "$T/$1.start.err" ] || { WHY="hook start of $1 said: $(first "$T/$1.start.err")"; return 1; }; }
hook_end_at() {
  printf 'asked: %s\ndone and said: %s\n' "$4" "$5" | as_at "$1" "$2" "$3" hook end --place "$2" --room "$3" > "$T/$1.end" 2> "$T/$1.end.err"
  [ ! -s "$T/$1.end.err" ] || { WHY="hook end of $1 said: $(first "$T/$1.end.err")"; return 1; }
  KEPT=$(sed -n 's/^kept turn \([^ ]*\) in room .*/\1/p' "$T/$1.end" | head -1)
  [ -n "$KEPT" ] || { WHY="hook end of $1 printed no 'kept turn <id> in room': $(first "$T/$1.end")"; return 1; }
}
hook_start_key() { as_at_key "$1" "$2" "$3" "$4" hook start --query "$5" --place "$2" --room "$3" > "$T/$1.start" 2> "$T/$1.start.err"; [ ! -s "$T/$1.start.err" ] || { WHY="hook start of $1 said: $(first "$T/$1.start.err")"; return 1; }; }
hook_end_key() {
  printf 'asked: %s\ndone and said: %s\n' "$5" "$6" | as_at_key "$1" "$2" "$3" "$4" hook end --place "$2" --room "$3" > "$T/$1.end" 2> "$T/$1.end.err"
  [ ! -s "$T/$1.end.err" ] || { WHY="hook end of $1 said: $(first "$T/$1.end.err")"; return 1; }
  KEPT=$(sed -n 's/^kept turn \([^ ]*\) in room .*/\1/p' "$T/$1.end" | head -1)
  [ -n "$KEPT" ] || { WHY="hook end of $1 printed no 'kept turn <id> in room': $(first "$T/$1.end")"; return 1; }
}

out() { python3 -I -c '
import json, sys
d = json.load(open(sys.argv[1]))
if d.get("answer") != "done": sys.exit(1)
v = (d.get("output") or {}).get(sys.argv[2])
print(v if isinstance(v, str) else json.dumps(v))' "$@" 2>/dev/null; }

# mcp_note <session> <place> <title> <text> <out>: one notes.create through a server of its own, as the harness starts it,
# with ONEIRON_SESSION set to the session (to show the tool path does not read it)
mcp_note() {
  python3 -I - "$HERE" "$M1_PROGRAM" "$T/a.seat" "$2" "$1" "$KA" "$SEAT" "$3" "$4" "$5" <<'PY'
import json, sys
here, program, door, place, session, key, person, title, text, out = sys.argv[1:11]
sys.path.insert(0, here)
import mcp_client  # noqa: E402
mcp_client.NEEDED = ["notes_create"]
note = {"kind": "observation", "title": title, "text": text, "tags": [], "about": [],
        "overrides": {"extraction": None, "level": None, "retention": None, "archive_after_days": None},
        "source": "Observed", "written_from": [], "origin": None}
cmd = ["env", "-i", "PATH=/usr/bin:/bin", "ONEIRON_REPLY_VIEW=whole", f"ONEIRON_DOOR={door}", f"ONEIRON_PLACE={place}",
       f"ONEIRON_SESSION={session}", program, "--as", key, "mcp"]
s = mcp_client.Session(cmd, 120)
try:
    mcp_client.opened(s, "A")
    made = s.done("notes_create", note, json.loads(place), person)
    json.dump({"ok": True, "note": made["note"]}, open(out, "w"))
finally:
    s.close()
PY
  [ "$(jget "$5" ok)" = true ] || { WHY="the MCP notes.create as $1 was not done: $(cat "$5" 2>/dev/null | head -c 500)"; return 1; }
}

# a call's output field as text or JSON (nothing when the call was not done)

wrote_of() { python3 -I -c '
import json, re, sys
d = json.load(open(sys.argv[1]))
if d.get("answer") != "done": sys.exit(2)
for t in (d.get("output") or {}).get("turns", []):
    if t.get("turn") != sys.argv[2]: continue
    text = "".join((m.get("text") or "") for m in t.get("messages") or [])
    m = re.search(r"(?:^|\n)wrote: (.*)$", text)
    if not m: print(""); sys.exit(0)
    print(" ".join(w.split(" ")[-1] for w in m.group(1).split(", ")))
    sys.exit(0)
sys.exit(3)' "$@" 2>/dev/null; }

room_read() { as_at "$1" "$2" "$3" call talk.read.room --place "$2" "{\"room\":\"$3\",\"after\":null,\"rows\":null}" > "$4" 2> "$4.err" || { WHY="talk.read.room as $1 was refused: $(first "$4.err" "$4")"; return 1; }; }

mcp_part() {
  local ask_a="read page 3 of the receipt scan" ask_b="compare the totals of page 4" na nb
  hook_start_at alpha "$PLACE" "$ROOM" "$ask_a" || return 1
  ask "notes.create of N_A as alpha (a command-line call)" "$T/na" as_at alpha "$PLACE" "$ROOM" call notes.create --place "$PLACE" "$(fill "$M2_NOTE" TITLE "Alpha's page" TEXT "alpha wrote this note")" || return 1
  na=$(out "$T/na" note) || { WHY="notes.create as alpha did not give a note: $(first "$T/na")"; return 1; }
  hook_start_at beta "$PLACE" "$ROOM" "$ask_b" || return 1
  mcp_note beta "$PLACE" "Beta's page" "beta wrote this note through its MCP server" "$T/nb" || return 1
  nb=$(jget "$T/nb" note) || { WHY="the MCP note gave no id: $(cat "$T/nb")"; return 1; }
  hook_end_at beta "$PLACE" "$ROOM" "$ask_b" "beta compared the totals" || return 1; local kept_b=$KEPT
  hook_end_at alpha "$PLACE" "$ROOM" "$ask_a" "alpha read page 3" || return 1; local kept_a=$KEPT
  room_read alpha "$PLACE" "$ROOM" "$T/room1" || return 1
  local wa wb; wa=$(wrote_of "$T/room1" "$kept_a") || return 1; wb=$(wrote_of "$T/room1" "$kept_b") || return 1
  passed "MCP: alpha (command line) wrote line '${wa:-none}'; beta (MCP) '${wb:-none}'; N_A=${na:0:12} N_B=${nb:0:12}"
  [ "$wa" = "$na" ] || { WHY="MCP part: alpha's end names 'wrote: ${wa:-none}', not its own note ${na:0:12} alone (beta's MCP note ${nb:0:12} is not in any session file, so alpha credited it too)"; return 1; }
  [ "$wb" = "$nb" ] || { WHY="MCP part: beta's end names 'wrote: ${wb:-none}', not its own MCP note ${nb:0:12}"; return 1; }
  MCP_LINE="alpha '${wa}' beta '${wb}'"
}

copies_part() {
  local ask_a="alpha reads the next page" ask_b="beta compares the next totals" na nb
  hook_start_key alpha2 "$PLACE2" "$ROOM2" "$KA" "$ask_a" || return 1
  hook_start_key beta2 "$PLACE2" "$ROOM2" "$KB" "$ask_b" || return 1
  ask "notes.create of N_A2 as alpha2 on the first key folder" "$T/na2" as_at_key alpha2 "$PLACE2" "$ROOM2" "$KA" call notes.create --place "$PLACE2" "$(fill "$M2_NOTE" TITLE "Alpha's next page" TEXT "alpha wrote this on its folder")" || return 1
  na=$(out "$T/na2" note) || { WHY="notes.create as alpha2 did not give a note: $(first "$T/na2")"; return 1; }
  ask "notes.create of N_B2 as beta2 on the copied key folder" "$T/nb2" as_at_key beta2 "$PLACE2" "$ROOM2" "$KB" call notes.create --place "$PLACE2" "$(fill "$M2_NOTE" TITLE "Beta's next page" TEXT "beta wrote this on its copy")" || return 1
  nb=$(out "$T/nb2" note) || { WHY="notes.create as beta2 did not give a note: $(first "$T/nb2")"; return 1; }
  hook_end_key beta2 "$PLACE2" "$ROOM2" "$KB" "$ask_b" "beta compared on its copy" || return 1; local kept_b=$KEPT
  hook_end_key alpha2 "$PLACE2" "$ROOM2" "$KA" "$ask_a" "alpha read on its folder" || return 1; local kept_a=$KEPT
  room_read alpha2 "$PLACE2" "$ROOM2" "$T/room2" || return 1
  local wa wb; wa=$(wrote_of "$T/room2" "$kept_a") || return 1; wb=$(wrote_of "$T/room2" "$kept_b") || return 1
  passed "copies: alpha2 (folder 1) wrote line '${wa:-none}'; beta2 (folder 2) '${wb:-none}'; N_A2=${na:0:12} N_B2=${nb:0:12}"
  [ "$wa" = "$na" ] || { WHY="copies part: alpha2's end names 'wrote: ${wa:-none}', not its own note ${na:0:12} alone (the copy's session file cannot see beta2's note, so alpha2 credited it too)"; return 1; }
  [ "$wb" = "$nb" ] || { WHY="copies part: beta2's end names 'wrote: ${wb:-none}', not its own note ${nb:0:12} alone (the first folder's session file cannot see alpha2's note, so beta2 credited it too)"; return 1; }
  COPIES_LINE="alpha2 '${wa}' beta2 '${wb}'"
}

check() {
  build || return 1
  need_a && need_pack notes && need_pack talk || return 1
  make_seat || return 1
  # M2_NOTES_PART: all (the default), mcp (part 1 alone), copies (part 2 alone; an independent invocation after part 1's red)
  case "${M2_NOTES_PART:-all}" in
    all) mcp_part || return 1; second_room || return 1; copies_part || return 1 ;;
    mcp) mcp_part || return 1 ;;
    copies) second_room || return 1; copies_part || return 1 ;;
    *) WHY="M2_NOTES_PART is '${M2_NOTES_PART}', not all, mcp or copies"; return 1 ;;
  esac
  WHY="one root: the session sidecar is a file in one key folder, written only by the command line's call; part ${M2_NOTES_PART:-all} ran; MCP gave ${MCP_LINE:-not run}; two copies gave ${COPIES_LINE:-not run}"
}

WHY=""; MCP_LINE=""; COPIES_LINE=""
if check; then echo "seat_note_own_session_mcp_copies: green ($WHY)"; exit 0; else echo "seat_note_own_session_mcp_copies: red (${WHY:-no answer})"; exit 1; fi
