#!/usr/bin/env bash
# form_refusal.sh: A REFUSED CALL NAMES THE FIELDS ITS FORM WANTS (row hole-form-refusal), on ONE machine only: host A, the
# machine it runs on.
#   [M1_PROGRAM=<oneiron>] bash tools/m2/form_refusal.sh [--keep]   (no program named: the tree's oneiron, built)
# Its own vault on A, started with the seats' side of the door (tools/m2/seat.sh), the packs notes and talk installed.
# The Owner makes a room and a seat as tools/m2/tool_fields.sh does (an agent let in, a narrow Grant by hand: the powers
# of pack.list_verbs and notes.create alone, its machine named, its key made and enrolled, added to the room). Then, as
# the seat through its MCP tool (tools/m2/form_refusal_client.py): notes_create with a text where its nested form
# `overrides` (Overrides) is wanted is refused host.door_frame and the text names every field of that nested form, and
# no word of the text given; with a field the form does not have it is refused host.door_frame and the text names that
# field and every field of the form; the call made again from what the two refusals named is taken (done, as the seat).
# One line: "form_refusal: green (...)" or "form_refusal: red (<the first answer that was not the expected one>)"; lines
# "passed: ..." come before it. --keep leaves A's folders. Exit 0 green, 1 red, 2 usage.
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
# No input of its own: the MCP servers it starts read their standard input from the client, not the caller's.
exec < /dev/null
m1_config
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
# No program named: the tree's own oneiron (hosts/home, which serves `mcp`), built here.
if [ -z "$M1_PROGRAM" ]; then
  ROOT=$(cd "$HERE/../.." && pwd)
  ( cd "$ROOT" && cargo build -q -p host-home ) >&2 || { echo "form_refusal: red (the tree's oneiron does not build)"; exit 1; }
  M1_PROGRAM=$ROOT/target/debug/oneiron
fi
T=$(mktemp -d /tmp/m2-form-refusal.XXXXXX)
trap m1_cleanup EXIT

# the one verb the seat calls: a read, so its narrow Grant is answered done
VERBS=(notes.create)
NAME=${M2_SEAT_NAME:-seat}
M2_INVITE='{"kind":"Agent","label":"@NAME@","lasts":86400000,"by_link":false,"asks_account":false}'
M2_ACCEPT='{"invitation":"@INVITATION@"}'
M2_GIVE='{"holder":{"kind":"Person","id":"@PERSON@"},"role":null,"powers":@POWERS@,"reach":"Vault","kind":"Ordinary","line_maxima":{},"widens":null}'
M2_NAME_AGENT='{"agent":"@PERSON@","machine":"@MACHINE@","moved_from":null}'
M2_ROOM_ADD='{"room":"@ROOM@","who":"@PERSON@","history":"Full","role":null}'
# an agent's note is what it observed: "only a human states" (ARCH-0040, memory.source_not_the_writers)
M2_NOTE=${M1_NOTE/UserStated/Observed}
SEAT=""; KA=""; POWERS=""; POWER_WORDS=""; ROOM=""
strip() { local s=${1#\"}; printf '%s' "${s%\"}"; }

# owner_list: the Owner's whole list at A's door names notes.create and pack.list_verbs; POWERS (a JSON list) and
# POWER_WORDS are their powers, the seat's narrow Grant
owner_list() {
  ask "pack.list_verbs on A" "$T/verbs" oa call pack.list_verbs null || return 1
  python3 -I -c '
import json, sys
d = json.load(open(sys.argv[1]))
verbs = d["output"] if isinstance(d, dict) and "output" in d else d
if not isinstance(verbs, list) or any(not isinstance(v, dict) or not isinstance(v.get("name"), str) or not isinstance(v.get("power"), str) for v in verbs):
    print("its output is no list of verbs with a name and a power", file=sys.stderr); sys.exit(1)
by = {v["name"]: v for v in verbs}
wanted = ["pack.list_verbs"] + sys.argv[2:]
missing = [n for n in wanted if n not in by]
if missing:
    print("the whole list does not name " + ", ".join(missing), file=sys.stderr); sys.exit(1)
powers = sorted({by[n]["power"] for n in wanted})
print(len(verbs)); print(", ".join(powers)); print(json.dumps(powers, separators=(",", ":")))
' "$T/verbs" "${VERBS[@]}" > "$T/list.out" 2> "$T/list.err" \
    || { WHY="pack.list_verbs on A does not give notes.create and its powers: $(first "$T/list.err" "$T/list.out" "$T/verbs")"; return 1; }
  local all; { read -r all; read -r POWER_WORDS; read -r POWERS; } < "$T/list.out"
  [[ "$all" =~ ^[0-9]+$ && -n "$POWERS" ]] || { WHY="pack.list_verbs on A gave no list to choose the seat's powers from: $(first "$T/list.out")"; return 1; }
  passed "pack.list_verbs on A at the Owner's door names $all verbs; the seat's narrow Grant takes the powers $POWER_WORDS of pack.list_verbs, ${VERBS[*]}"
}

# make_seat: the Owner's acts at A's door: the agent invited and let in, its narrow Grant, its machine named, its key
# made and enrolled, and it added to the room. No key is copied anywhere: this check runs on A alone.
make_seat() {
  ask "people.invite of an agent on A" "$T/inv" oa call people.invite "$(fill "$M2_INVITE" NAME "$NAME")" || return 1
  local inv; inv=$(unwrap < "$T/inv" > "$T/inv.json" && jget "$T/inv.json" invitation) || { WHY="people.invite on A answered no invitation: $(first "$T/inv")"; return 1; }
  SEAT=$(jget "$T/inv.json" person) || { WHY="people.invite on A answered no person: $(first "$T/inv")"; return 1; }
  ask "people.accept of the agent's invitation on A" "$T/acc" oa call people.accept "$(fill "$M2_ACCEPT" INVITATION "$inv")" || return 1
  [ "$(jget "$T/acc" answer)" = done ] || { WHY="people.accept on A did not answer done: $(first "$T/acc")"; return 1; }
  ask "grant.give of the narrow Grant (powers $POWER_WORDS, no role) to the seat on A" "$T/give" oa call grant.give "$(fill "$M2_GIVE" PERSON "$SEAT" POWERS "$POWERS")" || return 1
  [ "$(jget "$T/give" answer)" = done ] || { WHY="grant.give of the narrow Grant to the seat on A did not answer done: $(first "$T/give")"; return 1; }
  ask "machine.name_agent of the seat for machine ${A_MACHINE:0:12} on A" "$T/named" oa call machine.name_agent "$(fill "$M2_NAME_AGENT" PERSON "$SEAT" MACHINE "$A_MACHINE")" || return 1
  [ "$(jget "$T/named" answer)" = done ] || { WHY="machine.name_agent of the seat on A did not answer done: $(first "$T/named")"; return 1; }
  ask "scope.add_to_room of the seat on A" "$T/added" oa call scope.add_to_room --place "$PLACE" "$(fill "$M2_ROOM_ADD" ROOM "$ROOM" PERSON "$SEAT")" || return 1
  [ "$(jget "$T/added" answer)" = done ] || { WHY="scope.add_to_room of the seat on A did not answer done: $(first "$T/added")"; return 1; }
  KA=$T/seat
  ask "\`key new <folder> --person <seat>\` on A" "$T/key" oa key new "$KA" --person "$SEAT" || return 1
  local enrol; enrol=$(jget "$T/key" args_raw) || { WHY="\`key new --person\` on A printed no args_raw: $(first "$T/key")"; return 1; }
  local call; call="m2-form-refusal-enrol-$(basename "$T")"
  oa call people.enrol_key --call "$call" --args-raw "$enrol" > "$T/a.enrol" 2> "$T/a.enrol.err" \
    || { WHY="people.enrol_key of the seat's key on A was refused: $(first "$T/a.enrol.err" "$T/a.enrol")"; return 1; }
  case "$(jget "$T/a.enrol" answer)" in
    done) ;;
    held) owners_confirm "$call" "$enrol" || return 1 ;;
    *) WHY="people.enrol_key of the seat's key on A answered neither done nor held: $(first "$T/a.enrol")"; return 1 ;;
  esac
  passed "the seat ${SEAT:0:12} on A: let in, its narrow Grant, its machine named, in the room, its key enrolled"
}

server_on() {
  if [ "$1" = seat ]; then SRV=(env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$T/a.seat" "$M1_PROGRAM" --as "$KA" mcp); return; fi
  SRV=(env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$T/a.keys/door" "$M1_PROGRAM" mcp)
}
said() { python3 -I -c 'import json, sys; d = json.load(open(sys.argv[1])); print(d.get(sys.argv[2], ""))' "$1" "$2" 2>/dev/null; }
answered() {
  local out=$T/mcp.$1 who=$2 why
  [ "$(said "$out" ok)" = True ] && return 0
  why=$(said "$out" why)
  WHY="over MCP on A as $who: ${why:-the client printed no answer: $(first "$out")}${why:+$( [ -s "$out.err" ] && echo " (the server said: $(first "$out.err"))")}"; return 1
}
# told <side>: what the client read, in words
told() { said "$T/mcp.$1" line; }

form_refusal() {
  need_a && need_pack notes && need_pack talk || return 1
  owner_list || return 1
  ask "scope.make_room on A" "$T/rm" oa call scope.make_room --place "$PLACE" "$M1_MAKE_ROOM" || return 1
  ROOM=$(room_made "$T/rm") || { WHY="scope.make_room on A did not answer done with a room: $(first "$T/rm")"; return 1; }
  make_seat || return 1
  local -a SRV
  server_on seat
  python3 -I "$HERE/form_refusal_client.py" --place "$PLACE" --person "$SEAT" --base "$(fill "$M2_NOTE" TITLE "The pear store" TEXT "the late pears keep in the cold room")" \
    -- "${SRV[@]}" > "$T/mcp.seat" 2> "$T/mcp.seat.err"
  answered seat "the seat" || return 1
  passed "over MCP on A as the seat: $(told seat)"
}

WHY=""
if form_refusal; then
  echo "form_refusal: green (a refused call names the fields its form wants at the place that failed, to the leaf; the call made again from them is taken)"; exit 0
else echo "form_refusal: red (${WHY:-no answer})"; exit 1; fi
