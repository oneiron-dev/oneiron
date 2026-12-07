#!/usr/bin/env bash
# seat_note_own_edit_missed.sh: A SESSION THAT REVISES A NOTE IN PLACE DOES NOT NAME ITS OWN REVISION WHEN AN EARLIER
# SESSION CREATED THE NOTE (batch read of the team, second read; seat/session/turn/note continuity).
#   [M1_PROGRAM=<oneiron>] bash tools/m2/seat_note_own_edit_missed.sh [--keep]
# The sidecar of row t06-note-own-session-turn (hosts/node/src/hook.rs:194 note_session_write) records a memory.* call's
# `/document/entity` (hook.rs:201). But `memory.edit_document`'s input has the entity at the TOP level
# (core/core-gate-bodies/src/core_body/memory_edit.rs: DocumentEditForm { entity, .. }; docs/ops/attach.md: the plan is
# revised with {"entity": <the plan's id>, ...}), so an edit in place is recorded in NO session file. A later session's
# end then sees the note in the EARLIER session's file (hook.rs:214 others_notes) and leaves it out of its own `wrote:`
# line (hook.rs:823 wrote_since): its own revision is missing from the turn.
# The check: one seat, one key, one room, two sessions (gamma then delta):
#   gamma starts, writes the plan P (notes.create, ONEIRON_SESSION=gamma), ends;
#   delta starts, revises P in place (memory.edit_document, ONEIRON_SESSION=delta), ends.
# Expected (docs/ops/attach.md: `wrote:` names the notes the person wrote OR REVISED IN PLACE since that start):
#   delta's turn carries `wrote: plan P`. Observed with the sidecar as it stands: no `wrote:` line at all, because P is
# in gamma's session file and delta's edit was never recorded in delta's.
# One line: "seat_note_own_edit_missed: green (...)" or "seat_note_own_edit_missed: red (<what was not expected>)".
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
    *) sed -n '2,19p' "$0"; exit 2 ;;
  esac
done
exec < /dev/null
m1_config
M1_HOST_B=""
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
T=$(mktemp -d /tmp/m2-seat-note-edit.XXXXXX)
trap m1_cleanup EXIT

M2_INVITE='{"kind":"Agent","label":"lead","lasts":86400000,"by_link":false,"asks_account":false}'
M2_ACCEPT='{"invitation":"@INVITATION@"}'
M2_ROLE='{"holder":{"kind":"Person","id":"@PERSON@"},"role":"member","reach":"Vault"}'
M2_NAME_AGENT='{"agent":"@PERSON@","machine":"@MACHINE@","moved_from":null}'
M2_ADD='{"room":"@ROOM@","who":"@PERSON@","history":"Full","role":null}'
M2_KIND='{"kind":"plan","name":"Plan","extraction":"allowed","level":"vault","retention":"durable","archive_after_days":null}'
M2_NOTE='{"kind":"plan","title":"@TITLE@","text":"@TEXT@","tags":[],"about":[],"overrides":{"extraction":null,"level":null,"retention":null,"archive_after_days":null},"source":"Observed","written_from":[],"origin":null}'
M2_EDIT='{"entity":"@NOTE@","offset":0,"remove":0,"insert":"@TEXT@","source":"Observed","written_from":[]}'
M2_READ='{"document":{"entity":"@NOTE@","fork":null},"at":null}'
SEAT=""; KA=""; ROOM=""; P=""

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

as_sess() { local s=$1; shift; ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$T/a.seat" ONEIRON_AS="$KA" ONEIRON_PLACE="$PLACE" ONEIRON_ROOM="$ROOM" ONEIRON_SESSION="$s" timeout "${M1_CALL_SECS:-60}" "$M1_PROGRAM" --as "$KA" "$@" ); }
# a read made OUTSIDE any harness session: no sidecar file is written, as for a call of one's own that no harness brackets
as_plain() { ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$T/a.seat" ONEIRON_AS="$KA" ONEIRON_PLACE="$PLACE" ONEIRON_ROOM="$ROOM" timeout "${M1_CALL_SECS:-60}" "$M1_PROGRAM" --as "$KA" "$@" ); }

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
  local call; call="m2-seat-note-edit-enrol-$(basename "$T")"
  oa call people.enrol_key --call "$call" --args-raw "$enrol" > "$T/a.enrol" 2> "$T/a.enrol.err" \
    || { WHY="people.enrol_key of the person's key was refused: $(first "$T/a.enrol.err" "$T/a.enrol")"; return 1; }
  case "$(jget "$T/a.enrol" answer)" in
    done) ;;
    held) owners_confirm "$call" "$enrol" || return 1 ;;
    *) WHY="people.enrol_key answered neither done nor held: $(first "$T/a.enrol")"; return 1 ;;
  esac
  ask "notes.kind.register of the kind plan at the vault's place" "$T/kind" oa call notes.kind.register --place "$PLACE" "$M2_KIND" || return 1
  [ "$(jget "$T/kind" answer)" = done ] || { WHY="notes.kind.register of plan did not answer done: $(first "$T/kind")"; return 1; }
  ask "scope.make_room at the vault's place" "$T/rm" oa call scope.make_room --place "$PLACE" "$M1_MAKE_ROOM" || return 1
  ROOM=$(room_made "$T/rm") || { WHY="scope.make_room did not answer done with a room: $(first "$T/rm")"; return 1; }
  ask "scope.add_to_room of the person" "$T/add" oa call scope.add_to_room --place "$PLACE" "$(fill "$M2_ADD" ROOM "$ROOM" PERSON "$SEAT")" || return 1
  [ "$(jget "$T/add" answer)" = done ] || { WHY="scope.add_to_room did not answer done: $(first "$T/add")"; return 1; }
  passed "the seat ${SEAT:0:12}: a key of its own, the kind plan, a room at the vault's place ${PLACE:0:12}"
}

hook_start() { as_sess "$1" hook start --query "$2" --place "$PLACE" --room "$ROOM" > "$T/$1.start" 2> "$T/$1.start.err"; [ ! -s "$T/$1.start.err" ] || { WHY="hook start of $1 said: $(first "$T/$1.start.err")"; return 1; }; }
hook_end() {
  printf 'asked: %s\ndone and said: %s\n' "$2" "$3" | as_sess "$1" hook end --place "$PLACE" --room "$ROOM" > "$T/$1.end" 2> "$T/$1.end.err"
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

turn_text() { python3 -I -c '
import json, sys
d = json.load(open(sys.argv[1]))
if d.get("answer") != "done": sys.exit(2)
for t in (d.get("output") or {}).get("turns", []):
    if t.get("turn") == sys.argv[2]:
        print(" | ".join((m.get("text") or "").replace("\n", "\\n") for m in t.get("messages") or [])[:900]); sys.exit(0)
sys.exit(3)' "$@" 2>/dev/null; }

check() {
  build || return 1
  need_a && need_pack notes && need_pack talk || return 1
  make_seat || return 1
  # gamma writes the plan P in its own turn and ends before delta starts
  hook_start gamma "write the plan for the next row" || return 1
  ask "notes.create of the plan P as gamma" "$T/p" as_sess gamma call notes.create --place "$PLACE" "$(fill "$M2_NOTE" TITLE "The plan" TEXT "read the first ten pages")" || return 1
  P=$(out "$T/p" note) || { WHY="notes.create of the plan as gamma did not answer done with a note: $(first "$T/p")"; return 1; }
  hook_end gamma "write the plan for the next row" "the plan is written" || return 1
  # delta starts after P; it revises P in place; its end should name the revision
  hook_start delta "revise the plan in place" || return 1
  ask "memory.edit_document of P as delta" "$T/e" as_sess delta call memory.edit_document --place "$PLACE" "$(fill "$M2_EDIT" NOTE "$P" TEXT "revised: ")" || return 1
  [ "$(jget "$T/e" answer)" = done ] || { WHY="memory.edit_document as delta did not answer done: $(first "$T/e")"; return 1; }
  ask "memory.read_document_at of P as delta, outside a session (the edit stands)" "$T/r" as_plain call memory.read_document_at --place "$PLACE" "$(fill "$M2_READ" NOTE "$P")" || return 1
  local got; got=$(out "$T/r" text) || true
  [[ "$got" == *"revised:"* ]] || { WHY="delta's read does not give its revised text: $(first "$T/r")"; return 1; }
  hook_end delta "revise the plan in place" "the plan is revised" || return 1; local kept=$KEPT
  as_sess delta call talk.read.room --place "$PLACE" "{\"room\":\"$ROOM\",\"after\":null,\"rows\":null}" > "$T/room" 2> "$T/room.err" \
    || { WHY="talk.read.room as delta was refused: $(first "$T/room.err" "$T/room")"; return 1; }
  local wrote; wrote=$(wrote_of "$T/room" "$kept") || { WHY="the room does not give delta's turn $kept"; return 1; }
  passed "delta's turn ${kept:0:12} wrote line: '${wrote:-none}' (the plan ${P:0:12}, created by gamma's earlier session)"
  [ "$wrote" = "$P" ] || { WHY="delta's turn names 'wrote: ${wrote:-none}', not the plan ${P:0:12} it revised in place; the edit is in no session file (memory.edit_document's entity is top level) while gamma's create is, so the end leaves its own revision out; delta's last message: $(turn_text "$T/room" "$kept")"; return 1; }
  WHY="a later session's revision of the earlier session's plan names the plan in its turn: ${P:0:12}"
}

WHY=""
if check; then echo "seat_note_own_edit_missed: green ($WHY)"; exit 0; else echo "seat_note_own_edit_missed: red (${WHY:-no answer})"; exit 1; fi
