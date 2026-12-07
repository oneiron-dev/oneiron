#!/usr/bin/env bash
# seat_note_read_not_write.sh: A READ THROUGH ONE SESSION IS NOT A WRITE OF THAT SESSION (batch read of the team, second
# read; seat/session/turn/note continuity).
#   [M1_PROGRAM=<oneiron>] bash tools/m2/seat_note_read_not_write.sh [--keep]
# The fix of TEAM-06 (row t06-note-own-session-turn) notes a call's note in the key folder under the caller's session:
# hosts/node/src/hook.rs:194 note_session_write records notes.create's note AND every memory.* call's
# args.document.entity (line 201) when the answer is done. A memory.read_document_at is a read, not a write. This check:
# one seat, one key, one room, TWO sessions under the key (alpha and beta):
#   alpha starts turn A; alpha creates a note N (notes.create, ONEIRON_SESSION=alpha);
#   beta starts turn B; alpha revises N in place (memory.edit_document, ONEIRON_SESSION=alpha), after B's start;
#   beta READS N (memory.read_document_at, ONEIRON_SESSION=beta) - it writes nothing;
#   beta ends turn B; alpha ends turn A.
# Expected (docs/ops/attach.md: "never a note another session of the key wrote"; hosts/node/src/hook.rs:37):
#   beta's turn B carries no `wrote:` line (it wrote and revised nothing); alpha's turn A names N once.
# Observed with the sidecar as it stands: beta's read put N in beta's session file, so `others_notes` (hook.rs:214)
# no longer names it another session's, and beta's end credits ALPHA'S revision on its `wrote:` line.
# One line: "seat_note_read_not_write: green (...)" or "seat_note_read_not_write: red (<what was not expected>)".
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
    *) sed -n '2,20p' "$0"; exit 2 ;;
  esac
done
exec < /dev/null
m1_config
M1_HOST_B=""
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
T=$(mktemp -d /tmp/m2-seat-note-read.XXXXXX)
trap m1_cleanup EXIT

M2_INVITE='{"kind":"Agent","label":"lead","lasts":86400000,"by_link":false,"asks_account":false}'
M2_ACCEPT='{"invitation":"@INVITATION@"}'
M2_ROLE='{"holder":{"kind":"Person","id":"@PERSON@"},"role":"member","reach":"Vault"}'
M2_NAME_AGENT='{"agent":"@PERSON@","machine":"@MACHINE@","moved_from":null}'
M2_ADD='{"room":"@ROOM@","who":"@PERSON@","history":"Full","role":null}'
M2_NOTE='{"kind":"observation","title":"@TITLE@","text":"@TEXT@","tags":[],"about":[],"overrides":{"extraction":null,"level":null,"retention":null,"archive_after_days":null},"source":"Observed","written_from":[],"origin":null}'
M2_EDIT='{"entity":"@NOTE@","offset":0,"remove":0,"insert":"@TEXT@","source":"Observed","written_from":[]}'
M2_READ='{"document":{"entity":"@NOTE@","fork":null},"at":null}'
ASK_A="read page 3 of the receipt scan and keep each line"
ASK_B="compare the totals line of page 4 with the sum of its items"
SAID_A="page 3 read: 41 lines kept"
SAID_B="the totals of page 4 differ by 120 yen"
SEAT=""; KA=""; ROOM=""; N=""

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

# as_sess <session> <args...>: the program as the seat, holding only its key folder and the seats' path, with the one
# session variable a hooks-launched call gets; --as is the flag the command line reads (hosts/node/src/program.rs:24).
as_sess() { local s=$1; shift; ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$T/a.seat" ONEIRON_AS="$KA" ONEIRON_PLACE="$PLACE" ONEIRON_ROOM="$ROOM" ONEIRON_SESSION="$s" timeout "${M1_CALL_SECS:-60}" "$M1_PROGRAM" --as "$KA" "$@" ); }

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
  local enrol; enrol=$(jget "$T/key" args_raw) || { WHY="\`key new --person\` printed no args_raw: $(first "$T/key")"; return 1; }
  local call; call="m2-seat-note-read-enrol-$(basename "$T")"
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
  passed "the seat ${SEAT:0:12}: a key of its own enrolled, a room at the vault's place ${PLACE:0:12}"
}

hook_start() { as_sess "$1" hook start --query "$2" --place "$PLACE" --room "$ROOM" > "$T/$1.start" 2> "$T/$1.start.err"; [ ! -s "$T/$1.start.err" ] || { WHY="hook start of $1 said: $(first "$T/$1.start.err")"; return 1; }; }
hook_end() {
  printf 'asked: %s\ndone and said: %s\n' "$2" "$3" | as_sess "$1" hook end --place "$PLACE" --room "$ROOM" > "$T/$1.end" 2> "$T/$1.end.err"
  [ ! -s "$T/$1.end.err" ] || { WHY="hook end of $1 said: $(first "$T/$1.end.err")"; return 1; }
  KEPT=$(sed -n 's/^kept turn \([^ ]*\) in room .*/\1/p' "$T/$1.end" | head -1)
  [ -n "$KEPT" ] || { WHY="hook end of $1 printed no 'kept turn <id> in room': $(first "$T/$1.end")"; return 1; }
}

# a call's output field as text or JSON (nothing when the call was not done)
out() { python3 -I -c '
import json, sys
d = json.load(open(sys.argv[1]))
if d.get("answer") != "done": sys.exit(1)
v = (d.get("output") or {}).get(sys.argv[2])
print(v if isinstance(v, str) else json.dumps(v))' "$@" 2>/dev/null; }

# wrote_of <room file> <turn>: the `wrote:` note ids of that turn's last message, printed space-separated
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

turn_end_text() { python3 -I -c '
import json, sys
d = json.load(open(sys.argv[1]))
if d.get("answer") != "done": sys.exit(2)
for t in (d.get("output") or {}).get("turns", []):
    if t.get("turn") == sys.argv[2]:
        print(" | ".join((m.get("text") or "").replace("\n", "\\n") for m in t.get("messages") or [])[:900]); sys.exit(0)
sys.exit(3)' "$@" 2>/dev/null; }

room_read() { as_sess "$1" call talk.read.room --place "$PLACE" "{\"room\":\"$ROOM\",\"after\":null,\"rows\":null}" > "$2" 2> "$2.err" || { WHY="talk.read.room as $1 was refused: $(first "$2.err" "$2")"; return 1; }; }

check() {
  build || return 1
  need_a && need_pack notes && need_pack talk || return 1
  make_seat || return 1
  hook_start alpha "$ASK_A" || return 1
  ask "notes.create of N as alpha" "$T/n" as_sess alpha call notes.create --place "$PLACE" "$(fill "$M2_NOTE" TITLE "Page 3" TEXT "the receipt page 3 was read")" || return 1
  N=$(out "$T/n" note) || { WHY="notes.create as alpha did not answer done with a note: $(first "$T/n")"; return 1; }
  hook_start beta "$ASK_B" || return 1
  # alpha revises N AFTER beta's start: in beta's window if beta were its author
  ask "memory.edit_document of N as alpha (after beta's start)" "$T/e" as_sess alpha call memory.edit_document --place "$PLACE" "$(fill "$M2_EDIT" NOTE "$N" TEXT "revised: ")" || return 1
  [ "$(jget "$T/e" answer)" = done ] || { WHY="memory.edit_document as alpha did not answer done: $(first "$T/e")"; return 1; }
  # beta READS the document: a read, not a write; this is the ordinary way a plan is read (docs/ops/attach.md)
  ask "memory.read_document_at of N as beta" "$T/r" as_sess beta call memory.read_document_at --place "$PLACE" "$(fill "$M2_READ" NOTE "$N")" || return 1
  [ "$(jget "$T/r" answer)" = done ] || { WHY="memory.read_document_at as beta did not answer done: $(first "$T/r")"; return 1; }
  local got; got=$(out "$T/r" text) || true
  [[ "$got" == *"revised:"* ]] || { WHY="beta's read did not give alpha's revised text: $(first "$T/r")"; return 1; }
  hook_end beta "$ASK_B" "$SAID_B" || return 1; local kept_b=$KEPT
  hook_end alpha "$ASK_A" "$SAID_A" || return 1; local kept_a=$KEPT
  room_read alpha "$T/room" || return 1
  local wrote_b wrote_a
  wrote_b=$(wrote_of "$T/room" "$kept_b") || { WHY="the room does not give beta's turn $kept_b"; return 1; }
  wrote_a=$(wrote_of "$T/room" "$kept_a") || { WHY="the room does not give alpha's turn $kept_a"; return 1; }
  passed "beta's turn ${kept_b:0:12} wrote line: '${wrote_b:-none}'; alpha's turn ${kept_a:0:12}: '${wrote_a:-none}'"
  [ -z "$wrote_b" ] || { WHY="beta's turn names 'wrote: $wrote_b' although beta only READ the note alpha revised; beta's last message: $(turn_end_text "$T/room" "$kept_b")"; return 1; }
  [ "$wrote_a" = "$N" ] || { WHY="alpha's turn names 'wrote: ${wrote_a:-none}', not its own note $N: $(turn_end_text "$T/room" "$kept_a")"; return 1; }
  WHY="beta's read did not become beta's write: beta's turn names no note; alpha's turn names its own note ${N:0:12}"
}

WHY=""
if check; then echo "seat_note_read_not_write: green ($WHY)"; exit 0; else echo "seat_note_read_not_write: red (${WHY:-no answer})"; exit 1; fi
