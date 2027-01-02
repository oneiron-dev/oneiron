#!/usr/bin/env bash
# seat_tools.sh: A SEAT'S MCP TOOLS ARE EXACTLY THE VERBS ITS GRANT CAN CALL, EACH WITH THE FIELDS OF ITS FORM (row
# hole-seat-tools), on ONE machine only: host A, the machine it runs on. It never needs a second host.
#   M1_PROGRAM=<oneiron> bash tools/m2/seat_tools.sh [--keep]
# Its own vault on A, started with the seats' side of the door (tools/m2/seat.sh), the packs notes and talk installed
# (tools/m1/lib.sh). The Owner's whole list at the door (`pack.list_verbs`) is read, and a seat is made as step 2
# makes a builder on A (an agent invited, accepted, its machine named, its key made and enrolled), but with a narrow
# Grant given by hand (`grant.give`: no role, reach Vault, kind Ordinary, the powers of `pack.list_verbs`,
# `notes.create`, `notes.brief.view` and `notes.find` alone). Then an MCP client (tools/m2/seat_tools_client.py)
# speaks as the seat at the seats' side and checks that its tools are exactly the verbs of that list whose power the
# Grant holds, that every tool's input schema names its form's fields with the required ones marked, that
# `notes.brief.view` called with the one field its schema requires reads the Owner's note, that `notes.create` with
# the fields of its schema is answered by the Gate (done, or held for the Owner: Check-in asks for the write of an
# agent whose Grant names no role), that `grant.give_role` of admin by its dotted name parks an Owner Check-In hold,
# and that `grant.make_owner` by its dotted name is refused by the Gate; and the same
# client on the Owner's side checks that his list is whole, schemas alike.
# One line: "seat tools: green (...)" or "seat tools: red (<the first answer that was not the expected one>)"; lines
# "passed: ..." may come before it. --keep leaves A's folders. Exit 0 green, 1 red, 2 usage.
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
T=$(mktemp -d /tmp/m2-seat-tools.XXXXXX)
trap m1_cleanup EXIT

NAME=${M2_SEAT_NAME:-seat}
M2_INVITE='{"kind":"Agent","label":"@NAME@","lasts":86400000,"by_link":false,"asks_account":false}'
M2_ACCEPT='{"invitation":"@INVITATION@"}'
# the narrow Grant, by hand: the form grant.give (struct Give) as JSON; @POWERS@ is the JSON list of power names
M2_GIVE='{"holder":{"kind":"Person","id":"@PERSON@"},"role":null,"powers":@POWERS@,"reach":"Vault","kind":"Ordinary","line_maxima":{},"widens":null}'
# an agent's note is what it observed: "only a human states" (ARCH-0040, memory.source_not_the_writers)
M2_NOTE=${M1_NOTE/UserStated/Observed}
M2_NAME_AGENT='{"agent":"@PERSON@","machine":"@MACHINE@","moved_from":null}'
SEAT=""; KA=""; POWERS=""; POWER_WORDS=""; N_SEAT=""; M_ALL=""
PLAN_TEXT="the plan of the seat: read each scanned page and keep every line with its confidence"
strip() { local s=${1#\"}; printf '%s' "${s%\"}"; }

# owner_list: the Owner's whole list at A's door, and from it the seat's powers and the two lists of expected verbs:
# POWERS (a JSON list), POWER_WORDS (the same names, for the line), $T/expect.seat.json (every listed verb whose power
# is one of them) and $T/expect.owner.json (every listed verb)
owner_list() {
  ask "pack.list_verbs on A" "$T/verbs" oa call pack.list_verbs null || return 1
  python3 -I -c '
import json, sys
d = json.load(open(sys.argv[1]))
if isinstance(d, dict) and d.get("answer") not in (None, "done"):
    print("pack.list_verbs answered " + str(d.get("answer")) + ", not done", file=sys.stderr); sys.exit(1)
verbs = d["output"] if isinstance(d, dict) and "output" in d else d
if not isinstance(verbs, list) or not verbs or any(not isinstance(v, dict) or not isinstance(v.get("name"), str) or not isinstance(v.get("power"), str) for v in verbs):
    print("its output is no list of verbs with a name and a power", file=sys.stderr); sys.exit(1)
wanted = ["pack.list_verbs", "notes.create", "notes.brief.view", "notes.find"]
by = {v["name"]: v["power"] for v in verbs}
missing = [n for n in wanted if n not in by]
if missing:
    print("the whole list does not name " + ", ".join(missing), file=sys.stderr); sys.exit(1)
powers = sorted({by[n] for n in wanted})
callable_verbs = [v for v in verbs if v.get("granted") is True]
seat = sorted(v["name"] for v in callable_verbs if v["power"] in set(powers) or v["name"] == "checkin.request_opening")
whole = sorted(v["name"] for v in callable_verbs)
json.dump(seat, open(sys.argv[2], "w"))
json.dump(whole, open(sys.argv[3], "w"))
print(len(seat)); print(len(whole)); print(", ".join(powers)); print(json.dumps(powers, separators=(",", ":")))
' "$T/verbs" "$T/expect.seat.json" "$T/expect.owner.json" > "$T/list.out" 2> "$T/list.err" \
    || { WHY="pack.list_verbs on A gave no whole list to choose the seat's powers from: $(first "$T/list.err" "$T/list.out" "$T/verbs")"; return 1; }
  { read -r N_SEAT; read -r M_ALL; read -r POWER_WORDS; read -r POWERS; } < "$T/list.out"
  [[ "$N_SEAT" =~ ^[0-9]+$ && "$M_ALL" =~ ^[0-9]+$ && -n "$POWER_WORDS" && -n "$POWERS" ]] \
    || { WHY="pack.list_verbs on A gave no whole list to choose the seat's powers from: $(first "$T/list.out" "$T/verbs")"; return 1; }
  passed "pack.list_verbs on A at the Owner's door names $M_ALL verbs; the seat's narrow Grant takes the powers $POWER_WORDS, which $N_SEAT of them ask"
}

# make_seat: the Owner's acts at A's door, as step 2's make_builder on A: the agent invited and let in, its narrow
# Grant, its machine named, its key made and enrolled. No key is copied anywhere: this check runs on A alone.
make_seat() {
  ask "people.invite of an agent on A" "$T/inv" oa call people.invite "$(fill "$M2_INVITE" NAME "$NAME")" || return 1
  local inv; inv=$(unwrap < "$T/inv" > "$T/inv.json" && jget "$T/inv.json" invitation) || { WHY="people.invite on A answered no invitation: $(first "$T/inv")"; return 1; }
  SEAT=$(jget "$T/inv.json" person) || { WHY="people.invite on A answered no person: $(first "$T/inv")"; return 1; }
  ask "people.accept of the agent's invitation on A" "$T/acc" oa call people.accept "$(fill "$M2_ACCEPT" INVITATION "$inv")" || return 1
  [ "$(jget "$T/acc" answer)" = done ] && [ "$(unwrap < "$T/acc" | tr -d '"')" = "$SEAT" ] \
    || { WHY="people.accept on A did not answer done with the person $SEAT: $(first "$T/acc")"; return 1; }
  ask "people.read on A" "$T/who" oa call people.read null || return 1
  ask "grant.give of the narrow Grant (powers $POWER_WORDS, no role) to the seat on A" "$T/give" oa call grant.give "$(fill "$M2_GIVE" PERSON "$SEAT" POWERS "$POWERS")" || return 1
  [ "$(jget "$T/give" answer)" = done ] || { WHY="grant.give of the narrow Grant to the seat on A did not answer done: $(first "$T/give")"; return 1; }
  # GR-8 (ARCH-0093 1.6): an agent's Grant counts on a machine named for it; elsewhere its writes wait. The Owner names
  # this machine for the seat (machine.name_agent, his own act).
  local m; for m in "$A_MACHINE"; do
    ask "machine.name_agent of the seat for machine ${m:0:12} on A" "$T/named.$m" oa call machine.name_agent "$(fill "$M2_NAME_AGENT" PERSON "$SEAT" MACHINE "$m")" || return 1
    [ "$(jget "$T/named.$m" answer)" = done ] || { WHY="machine.name_agent of the seat for machine ${m:0:12} on A did not answer done: $(first "$T/named.$m")"; return 1; }
  done
  KA=$T/seat
  ask "\`key new <folder> --person <seat>\` on A" "$T/key" oa key new "$KA" --person "$SEAT" || return 1
  local enrol; enrol=$(jget "$T/key" args_raw) || { WHY="\`key new --person\` on A printed no args_raw: $(first "$T/key")"; return 1; }
  local call; call="m2-seat-enrol-$(basename "$T")"
  oa call people.enrol_key --call "$call" --args-raw "$enrol" > "$T/a.enrol" 2> "$T/a.enrol.err" \
    || { WHY="people.enrol_key of the seat's key on A was refused: $(first "$T/a.enrol.err" "$T/a.enrol")"; return 1; }
  case "$(jget "$T/a.enrol" answer)" in
    done) passed "people.enrol_key of the seat's key on A answered done at once" ;;
    held) owners_confirm "$call" "$enrol" || return 1 ;;
    *) WHY="people.enrol_key of the seat's key on A answered neither done nor held: $(first "$T/a.enrol")"; return 1 ;;
  esac
}

# server_on <seat|owner>: the server as a harness starts it, into SRV. As the seat: only the seat's key folder and
# the seats' side of the door. As the Owner: no --as, the machine's key on the Owner's side.
server_on() {
  if [ "$1" = seat ]; then SRV=(env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$T/a.seat" "$M1_PROGRAM" --as "$KA" mcp); return; fi
  SRV=(env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$T/a.keys/door" "$M1_PROGRAM" mcp)
}
# said <file> <key>: a field of the client's one JSON line
said() { python3 -I -c 'import json, sys; d = json.load(open(sys.argv[1])); print(d.get(sys.argv[2], ""))' "$1" "$2" 2>/dev/null; }

# answered <seat|owner> <who>: the client on that side said ok; else WHY is its first answer not expected (or the server's words)
answered() {
  local out=$T/mcp.$1 who=$2 why
  [ "$(said "$out" ok)" = True ] && return 0
  why=$(said "$out" why)
  WHY="over MCP on A as $who: ${why:-the client printed no answer: $(first "$out")}${why:+$( [ -s "$out.err" ] && echo " (the server said: $(first "$out.err"))")}"; return 1
}

seat_tools() {
  need_a && need_pack notes && need_pack talk || return 1
  owner_list || return 1
  a_note "The plan of the seat" "$PLAN_TEXT" || return 1; local plan; plan=$(strip "$NOTE")
  make_seat || return 1
  local text="the seat wrote this note through MCP with the fields of the notes.create tool"
  local -a SRV; server_on seat
  python3 -I "$HERE/seat_tools_client.py" --place "$PLACE" --person "$SEAT" --expect "$T/expect.seat.json" \
    --owner-note "$plan" --owner-text "$PLAN_TEXT" \
    --note-args "$(fill "$M2_NOTE" TITLE "From the seat through MCP" TEXT "$text")" -- "${SRV[@]}" > "$T/mcp.seat" 2> "$T/mcp.seat.err"
  answered seat "the seat" || return 1
  local write; write=$(said "$T/mcp.seat" write)
  passed "over MCP on A as the seat: $(said "$T/mcp.seat" tools) tools listed, exactly the verbs of its Grant, the Owner's note read by notes.brief.view called with the one field its schema requires, notes.create with the fields of its schema answered $write, grant.give_role parked an Owner Check-In hold, and grant.make_owner by its name refused: $(said "$T/mcp.seat" refused)"
  server_on owner
  python3 -I "$HERE/seat_tools_client.py" --owner-side --place "$PLACE" --expect "$T/expect.owner.json" \
    -- "${SRV[@]}" > "$T/mcp.owner" 2> "$T/mcp.owner.err"
  answered owner "the Owner" || return 1
  passed "over MCP on A as the Owner: $(said "$T/mcp.owner" tools) tools listed, the whole list, every schema with its form's fields"
  local n k m word
  n=$(said "$T/mcp.seat" tools); k=$(said "$T/mcp.seat" with_fields); m=$(said "$T/mcp.owner" tools)
  word=$(said "$T/mcp.seat" refused | grep -oE 'grant\.[A-Za-z0-9_]+' | head -1); [ -n "$word" ] || word=$(said "$T/mcp.seat" refused)
  WHY="the seat's list is exactly the $n verbs its Grant can call of $m in force (powers $POWER_WORDS), every input schema has the fields of its form with the required ones marked ($k of $n with fields), notes.brief.view was called with the field its schema requires and answered done as the seat, notes.create with the fields of its schema was answered $write by the Gate, grant.give_role parked an Owner Check-In hold and grant.make_owner by its name was refused by the Gate: $word, the Owner's list is whole: $m tools"
}

WHY=""
if seat_tools; then echo "seat tools: green ($WHY)"; exit 0; else echo "seat tools: red (${WHY:-no answer})"; exit 1; fi
