#!/usr/bin/env bash
# step2.sh: M2 STEP 2, "an outside agent reaches the door over MCP as itself" (row m2-mcp), on two of our machines. Host A
# is the machine it runs on; host B is reached by ssh at M1_HOST_B (unset: a second host on this machine, and the step
# stays red), as in tools/m1.
#   M1_PROGRAM=<oneiron> [M1_HOST_B=<ssh name>] bash tools/m2/step2.sh [--keep]
# The Owner makes the vault on A and joins B (tools/m1/lib.sh), writes the plan of the company as a note, and makes a
# lead as step 1 makes a builder (an agent with the role member, named for both machines, with a key of its own enrolled
# and copied to B); he makes a room and adds the lead to it. Then an MCP client (tools/m2/mcp_client.py) that holds only
# the lead's key folder and the door's path starts `<program> --as <folder> mcp` (`env -i`, ONEIRON_DOOR) on A and speaks
# MCP to it: initialize; tools/list (call, help, reply_more); help lists the lead's verbs. Through call: notes.create,
# read back; the Owner's note read; notes.find finds the note; a turn posted in the room and the room read back;
# grant.give_role of admin to itself, absent from help, parks an Owner Check-In hold, and grant.make_owner of itself,
# also absent from help, comes back refused in the Gate's words. Every done call's receipt
# names the lead. On B via ssh: initialize, tools/list, help, and the note from A read through call. One line: "step 2
# green: ..." or "step 2 red: <the first answer not expected>"; lines "passed: ..." come before it. --keep leaves both
# hosts' folders. Exit 0 green, 1 red, 2 usage.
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
# No input of its own: each ssh to B would read the caller's standard input.
exec < /dev/null
m1_config
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
T=$(mktemp -d /tmp/m2-step2.XXXXXX)
trap m1_cleanup EXIT

NAME=${M2_LEAD_NAME:-lead}
PLAN_TEXT="the plan of ja-ocr: read each scanned page, keep every line with its confidence, ask in the room when a page is unclear"
M2_INVITE='{"kind":"Agent","label":"@NAME@","lasts":86400000,"by_link":false,"asks_account":false}'
M2_ACCEPT='{"invitation":"@INVITATION@"}'
M2_ROLE='{"holder":{"kind":"Person","id":"@PERSON@"},"role":"member","reach":"Vault"}'
M2_ADD='{"room":"@ROOM@","who":"@PERSON@","history":"FromNow","role":null}'
# an agent's note is what it observed: "only a human states" (ARCH-0040, memory.source_not_the_writers)
M2_NOTE=${M1_NOTE/UserStated/Observed}
M2_NAME_AGENT='{"agent":"@PERSON@","machine":"@MACHINE@","moved_from":null}'
BUILDER=""; KA=""; KB=""
strip() { local s=${1#\"}; printf '%s' "${s%\"}"; }

# make_builder: the Owner's acts at A's door: the agent invited and let in, its role, its key made and enrolled
make_builder() {
  ask "people.invite of an agent on A" "$T/inv" oa call people.invite "$(fill "$M2_INVITE" NAME "$NAME")" || return 1
  local inv; inv=$(unwrap < "$T/inv" > "$T/inv.json" && jget "$T/inv.json" invitation) || { WHY="people.invite on A answered no invitation: $(first "$T/inv")"; return 1; }
  BUILDER=$(jget "$T/inv.json" person) || { WHY="people.invite on A answered no person: $(first "$T/inv")"; return 1; }
  ask "people.accept of the agent's invitation on A" "$T/acc" oa call people.accept "$(fill "$M2_ACCEPT" INVITATION "$inv")" || return 1
  [ "$(jget "$T/acc" answer)" = done ] && [ "$(unwrap < "$T/acc" | tr -d '"')" = "$BUILDER" ] \
    || { WHY="people.accept on A did not answer done with the person $BUILDER: $(first "$T/acc")"; return 1; }
  ask "people.read on A" "$T/who" oa call people.read null || return 1
  ask "grant.give_role of member to the builder on A" "$T/role" oa call grant.give_role "$(fill "$M2_ROLE" PERSON "$BUILDER")" || return 1
  [ "$(jget "$T/role" answer)" = done ] || { WHY="grant.give_role of member to the builder on A did not answer done: $(first "$T/role")"; return 1; }
  # GR-8 (ARCH-0093 1.6): an agent's Grant counts on a machine named for it; elsewhere its writes wait. The Owner names
  # both machines for the builder (machine.name_agent, his own act).
  local m; for m in "$A_MACHINE" "$B_MACHINE"; do
    ask "machine.name_agent of the builder for machine ${m:0:12} on A" "$T/named.$m" oa call machine.name_agent "$(fill "$M2_NAME_AGENT" PERSON "$BUILDER" MACHINE "$m")" || return 1
    [ "$(jget "$T/named.$m" answer)" = done ] || { WHY="machine.name_agent of the builder for machine ${m:0:12} on A did not answer done: $(first "$T/named.$m")"; return 1; }
  done
  KA=$T/builder
  ask "\`key new <folder> --person <builder>\` on A" "$T/key" oa key new "$KA" --person "$BUILDER" || return 1
  local enrol; enrol=$(jget "$T/key" args_raw) || { WHY="\`key new --person\` on A printed no args_raw: $(first "$T/key")"; return 1; }
  local call; call="m2-builder-enrol-$(basename "$T")"
  oa call people.enrol_key --call "$call" --args-raw "$enrol" > "$T/a.enrol" 2> "$T/a.enrol.err" \
    || { WHY="people.enrol_key of the builder's key on A was refused: $(first "$T/a.enrol.err" "$T/a.enrol")"; return 1; }
  case "$(jget "$T/a.enrol" answer)" in
    done) passed "people.enrol_key of the builder's key on A answered done at once" ;;
    held) owners_confirm "$call" "$enrol" || return 1 ;;
    *) WHY="people.enrol_key of the builder's key on A answered neither done nor held: $(first "$T/a.enrol")"; return 1 ;;
  esac
  # the key folder goes to B as it is: the builder's session there holds it and the door's path, nothing else
  if [ -n "$M1_HOST_B" ]; then
    KB=$TB/builder
    scp -q -r -o BatchMode=yes "$KA" "$M1_HOST_B:$KB" 2> "$T/kb.err" || { WHY="the builder's key folder does not copy to B: $(first "$T/kb.err")"; return 1; }
  else
    KB=$TB/builder; cp -a "$KA" "$KB"
  fi
}


# server_on <a|b>: the server as a harness starts it, holding only the lead's key folder and the door's path, into SRV
server_on() {
  if [ "$1" = a ]; then SRV=(env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$T/a.seat" "$M1_PROGRAM" --as "$KA" mcp); return; fi
  local inner="cd $TB && exec env -i PATH=/usr/bin:/bin ONEIRON_DOOR=$TB/b.seat $TB/o --as $KB mcp"
  if [ -n "$M1_HOST_B" ]; then SRV=("${M1_SSH[@]}" "$M1_HOST_B" "$inner"); else SRV=(bash -c "$inner"); fi
}
# said <file> <key>: a field of the client's one JSON line
said() { python3 -I -c 'import json, sys; d = json.load(open(sys.argv[1])); print(d.get(sys.argv[2], ""))' "$1" "$2" 2>/dev/null; }

# answered <a|b>: the client on that machine said ok; else WHY is its first answer not expected (or the server's words)
answered() {
  local out=$T/mcp.$1 why
  [ "$(said "$out" ok)" = True ] && return 0
  why=$(said "$out" why)
  WHY="over MCP on ${1^^} as the lead: ${why:-the client printed no answer: $(first "$out")}${why:+$( [ -s "$out.err" ] && echo " (the server said: $(first "$out.err"))")}"; return 1
}

step2() {
  need_a && need_pack notes && need_pack talk && need_b || return 1
  a_note "The plan of ja-ocr" "$PLAN_TEXT" || return 1; local plan; plan=$(strip "$NOTE")
  make_builder || return 1
  ask "scope.make_room on A" "$T/rm" oa call scope.make_room --place "$PLACE" "$M1_MAKE_ROOM" || return 1
  local room; room=$(room_made "$T/rm") || { WHY="scope.make_room on A made no room: $(first "$T/rm")"; return 1; }
  ask "scope.add_to_room of the lead on A" "$T/add" oa call scope.add_to_room --place "$PLACE" "$(fill "$M2_ADD" ROOM "$room" PERSON "$BUILDER")" || return 1
  [ "$(jget "$T/add" answer)" = done ] || { WHY="scope.add_to_room of the lead on A did not answer done: $(first "$T/add")"; return 1; }
  local text="the lead wrote this medlar note through MCP on the first machine"
  local turn; turn=$(fill "$M1_TURN" ROOM "$room" THREAD null HEAD null TEXT "page 12 is unclear in its second column: shall I keep it")
  local -a SRV; server_on a
  python3 -I "$HERE/mcp_client.py" --side a --place "$PLACE" --person "$BUILDER" --owner "$OWNER" --owner-note "$plan" \
    --owner-text "$PLAN_TEXT" --note-args "$(fill "$M2_NOTE" TITLE "From the lead through MCP" TEXT "$text")" --words medlar \
    --turn-args "$turn" --room "$room" -- "${SRV[@]}" > "$T/mcp.a" 2> "$T/mcp.a.err"
  answered a || return 1
  local note; note=$(said "$T/mcp.a" note)
  passed "over MCP on A the lead was answered as itself: $(said "$T/mcp.a" tools) tools listed, note ${note:0:12} written and read back, the Owner's note read, the note found by its words, turn $(said "$T/mcp.a" turn | cut -c1-12) posted and read in the room, grant.give_role of admin parked an Owner Check-In hold, and grant.make_owner came back refused: $(said "$T/mcp.a" refused)"
  server_on b
  python3 -I "$HERE/mcp_client.py" --side b --place "$PLACE" --person "$BUILDER" --note "$note" --note-text "$text" --secs 90 \
    -- "${SRV[@]}" > "$T/mcp.b" 2> "$T/mcp.b.err"
  answered b || return 1
  if [ -z "$M1_HOST_B" ]; then
    WHY="the lead spoke over MCP as itself on two hosts ON THIS MACHINE; no second machine: M1_HOST_B is not set (nor in $M1_CONF_FILE)"; return 1
  fi
  WHY="an MCP client holding only the person's key and the door's path was answered as that person on A and on B: initialize and tools/list answered, a note was written and read back, the Owner's note was read, the search found the note, a turn was posted and read in a room, grant.give_role of admin parked an Owner Check-In hold and grant.make_owner came back with the Gate's refusal, and the note written on A was read through MCP on B (person ${BUILDER:0:12}, an agent with the role member; $(said "$T/mcp.a" tools) tools on A, $(said "$T/mcp.b" tools) on B; the refusal's word $(said "$T/mcp.a" word); note ${note:0:12}; B is $M1_HOST_B)"
}

WHY=""
if step2; then echo "step 2 green: $WHY"; exit 0; else echo "step 2 red: ${WHY:-no answer}"; exit 1; fi
