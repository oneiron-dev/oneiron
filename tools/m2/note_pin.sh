#!/usr/bin/env bash
# note_pin.sh: A WRITE OF A NOTE ANSWERS ITS PIN, AND A READ AT A PIN TAKES AND GIVES ONE PIN (row hole-note-pin; hole 4
# of ja-ocr's first real turn). Host A is the machine it runs on; it needs no second host.
#   [M1_PROGRAM=<oneiron>] bash tools/m2/note_pin.sh [--keep]
# With no M1_PROGRAM, the program of this tree is built as tools/m2/idle.sh builds it. It runs alone, in its own vault
# on A by tools/m1/lib.sh, prints one line and stops its host. It touches no trial vault. The Owner makes the vault,
# registers the kind plan at the company's place and makes a lead as step 5 makes one (an agent whose role member
# reaches that place, its own key enrolled), with the seats' side of the door open (tools/m2/seat.sh). Then the lead,
# holding only its key folder and the path of the seats' side, TWICE, first through the keyed door (`--as <key> call`)
# and then through the MCP server (`--as <key> mcp`, tools/m2/pin_client.py): notes.create of a plan, which answers one
# pin; memory.edit_document of the whole text, which answers another; memory.read_document_at with the first pin as
# `at`, which gives the first text and that same pin; and at no version, which gives the revised text and the second
# pin. One line: "note pin: green (...)" or "note pin: red (<the first answer not expected>)"; lines "passed: ..." come
# before it. --keep leaves the host's folder. Exit 0 green, 1 red, 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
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
exec < /dev/null
m1_config
M1_HOST_B=""
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
T=$(mktemp -d /tmp/m2-note-pin.XXXXXX)
trap m1_cleanup EXIT

M2_INVITE='{"kind":"Agent","label":"lead","lasts":86400000,"by_link":false,"asks_account":false}'
M2_ACCEPT='{"invitation":"@INVITATION@"}'
M2_ROLE='{"holder":{"kind":"Person","id":"@PERSON@"},"role":"member","reach":{"At":@PLACE@}}'
M2_NAME_AGENT='{"agent":"@PERSON@","machine":"@MACHINE@","moved_from":null}'
M2_KIND='{"kind":"plan","name":"Plan","extraction":"allowed","level":"vault","retention":"durable","archive_after_days":null}'
M2_NOTE='{"kind":"plan","title":"@TITLE@","text":"@TEXT@","tags":[],"about":[],"overrides":{"extraction":null,"level":null,"retention":null,"archive_after_days":null},"source":"Observed","written_from":[],"origin":null}'
M2_EDIT='{"entity":"@NOTE@","offset":0,"remove":@REMOVE@,"insert":"@TEXT@","source":"Observed","written_from":[]}'
M2_AT='{"document":{"entity":"@NOTE@","fork":null},"at":@AT@}'
FIRST_TEXT="the plan of ja-ocr: read each scanned receipt, keep every line with its confidence, ask in the room when a page is unclear"
PLAN_TEXT="the plan of ja-ocr, revised: read each scanned receipt, keep every line with its confidence, read a line under 0.6 a second time before it is kept, ask in the room when a page is unclear"
LEAD=""; KA=""; COMPANY=""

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
# as_a <args...>: the program, in a session that holds only the lead's key folder and the path of the seats' side
as_a() { ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$T/a.seat" timeout "${M1_CALL_SECS:-60}" "$M1_PROGRAM" --as "$KA" "$@" ); }
# out <file> <field>: a field of a done call's output (a string bare, anything else as JSON); nothing when not done
out() { python3 -I -c '
import json, sys
d = json.load(open(sys.argv[1]))
if d.get("answer") != "done": sys.exit(1)
v = (d.get("output") or {}).get(sys.argv[2])
print(v if isinstance(v, str) else json.dumps(v))' "$@" 2>/dev/null; }
one_pin() { [[ "$1" =~ ^[0-9a-f]{66}$ ]]; }

make_lead() {
  ask "people.invite of an agent on A" "$T/inv" oa call people.invite "$M2_INVITE" || return 1
  local inv; inv=$(unwrap < "$T/inv" > "$T/inv.json" && jget "$T/inv.json" invitation) || { WHY="people.invite on A answered no invitation: $(first "$T/inv")"; return 1; }
  LEAD=$(jget "$T/inv.json" person) || { WHY="people.invite on A answered no person: $(first "$T/inv")"; return 1; }
  ask "people.accept of the agent's invitation on A" "$T/acc" oa call people.accept "$(fill "$M2_ACCEPT" INVITATION "$inv")" || return 1
  ask "grant.give_role of member at the company's place to the lead on A" "$T/role" oa call grant.give_role "$(fill "$M2_ROLE" PERSON "$LEAD" PLACE "$COMPANY")" || return 1
  [ "$(jget "$T/role" answer)" = done ] || { WHY="grant.give_role of member at the company's place to the lead on A did not answer done: $(first "$T/role")"; return 1; }
  ask "machine.name_agent of the lead for A" "$T/named" oa call machine.name_agent "$(fill "$M2_NAME_AGENT" PERSON "$LEAD" MACHINE "$A_MACHINE")" || return 1
  KA=$T/lead
  ask "\`key new <folder> --person <lead>\` on A" "$T/key" oa key new "$KA" --person "$LEAD" || return 1
  local enrol; enrol=$(jget "$T/key" args_raw) || { WHY="\`key new --person\` on A printed no args_raw: $(first "$T/key")"; return 1; }
  local call; call="m2-pin-enrol-$(basename "$T")"
  oa call people.enrol_key --call "$call" --args-raw "$enrol" > "$T/a.enrol" 2> "$T/a.enrol.err" \
    || { WHY="people.enrol_key of the lead's key on A was refused: $(first "$T/a.enrol.err" "$T/a.enrol")"; return 1; }
  case "$(jget "$T/a.enrol" answer)" in
    done) ;;
    held) owners_confirm "$call" "$enrol" || return 1 ;;
    *) WHY="people.enrol_key of the lead's key on A answered neither done nor held: $(first "$T/a.enrol")"; return 1 ;;
  esac
}

# by_the_door: create, revise, read at the first pin and at no version, each one call of the lead at the seats' side
by_the_door() {
  local via="through the keyed door" note p1 p2
  ask "notes.create $via" "$T/d.c" as_a call notes.create --place "$COMPANY" "$(fill "$M2_NOTE" TITLE "The plan, by the door" TEXT "$FIRST_TEXT")" || return 1
  note=$(out "$T/d.c" note); p1=$(out "$T/d.c" pin)
  one_pin "$p1" || { WHY="notes.create $via answered no one pin: $(unwrap < "$T/d.c" | head -c 300)"; return 1; }
  ask "memory.edit_document $via" "$T/d.e" as_a call memory.edit_document --place "$COMPANY" "$(fill "$M2_EDIT" NOTE "$note" REMOVE "${#FIRST_TEXT}" TEXT "$PLAN_TEXT")" || return 1
  p2=$(out "$T/d.e" pin)
  one_pin "$p2" && [ "$p2" != "$p1" ] || { WHY="memory.edit_document $via answered no one pin of its own (the first is $p1): $(unwrap < "$T/d.e" | head -c 300)"; return 1; }
  ask "memory.read_document_at the first pin $via" "$T/d.r1" as_a call memory.read_document_at --place "$COMPANY" "$(fill "$M2_AT" NOTE "$note" AT "\"$p1\"")" || return 1
  [ "$(out "$T/d.r1" text)" = "$FIRST_TEXT" ] && [ "$(out "$T/d.r1" pin)" = "$p1" ] \
    || { WHY="memory.read_document_at the first pin $p1 $via did not give the first text and that same pin: $(unwrap < "$T/d.r1" | head -c 300)"; return 1; }
  ask "memory.read_document_at no version $via" "$T/d.r2" as_a call memory.read_document_at --place "$COMPANY" "$(fill "$M2_AT" NOTE "$note" AT null)" || return 1
  [ "$(out "$T/d.r2" text)" = "$PLAN_TEXT" ] && [ "$(out "$T/d.r2" pin)" = "$p2" ] \
    || { WHY="memory.read_document_at no version $via did not give the revised text and the pin $p2 of the revision: $(unwrap < "$T/d.r2" | head -c 300)"; return 1; }
  passed "$via the lead created the note ${note:0:12} (pin ${p1:0:12}), revised it (pin ${p2:0:12}), and read the first text at the first pin, answered with that same pin"
}

# by_mcp: the same, as a harness does it: one MCP server of the lead, four tool calls
by_mcp() {
  python3 -I "$HERE/pin_client.py" --place "$COMPANY" --person "$LEAD" --first-text "$FIRST_TEXT" --plan-text "$PLAN_TEXT" \
    -- env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$T/a.seat" "$M1_PROGRAM" --as "$KA" mcp --place "$COMPANY" > "$T/m.out" 2> "$T/m.err"
  local ok why
  ok=$(jget "$T/m.out" ok); why=$(jget "$T/m.out" why)
  [ "$ok" = true ] || [ "$ok" = True ] || { WHY="through the MCP server as the lead: ${why:-the client printed no answer: $(first "$T/m.out" "$T/m.err")}"; return 1; }
  passed "through the MCP server the lead created the note $(jget "$T/m.out" note | cut -c1-12) (pin $(jget "$T/m.out" first_pin | cut -c1-12)), revised it (pin $(jget "$T/m.out" second_pin | cut -c1-12)), and read the first text at the first pin, answered with that same pin"
}

note_pin() {
  build || return 1
  need_a && need_pack notes || return 1
  own_key_only a || return 1
  ask "\`id\` on A (the company's own place)" "$T/company" oa id || return 1
  COMPANY=$(head -1 "$T/company"); [ -n "$COMPANY" ] || { WHY="\`id\` on A drew no place for the company"; return 1; }
  ask "notes.kind.register of the kind plan at the company's place on A" "$T/kind" oa call notes.kind.register --place "$COMPANY" "$M2_KIND" || return 1
  [ "$(jget "$T/kind" answer)" = done ] || { WHY="notes.kind.register of the kind plan did not answer done: $(first "$T/kind")"; return 1; }
  make_lead || return 1
  by_the_door && by_mcp
}

WHY=""
if note_pin; then echo "note pin: green (create and revise each returned one pin, the read at the first pin gave the first text and that same pin)"; exit 0
else echo "note pin: red (${WHY:-no answer})"; exit 1; fi
