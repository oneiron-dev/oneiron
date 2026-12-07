#!/usr/bin/env bash
# write_retry_once.sh: A CALLER-NAMED WRITE SENT TWICE MAKES ONE NOTE (row hole-write-retry-once; M2-12 of the batch read
# of M2: a write over MCP that carried the caller's own name for it and was sent again after a lost reply made two notes,
# because the MCP server dropped the name on its way to the door). On ONE machine only: host A, the machine it runs on.
#   [M1_PROGRAM=<oneiron>] bash tools/m2/write_retry_once.sh [--keep]
# With no M1_PROGRAM, the program of this tree is built as tools/m2/reply_budget.sh builds it. Its own vault on A,
# started with the seats' side of the door (tools/m2/seat.sh), the pack notes installed; it touches no trial vault and no
# vault of the lane. The Owner makes a seat as reply_budget.sh makes one (an agent let in, the role member, its machine
# named, its key made and enrolled), and the kit of tools/m2/attach.sh prints its MCP config. Through that server, each
# send in a process of its own (tools/m2/write_retry_once_client.py): notes_create's schema names `call`; a named write
# sent again from another session answers with the first answer (note and receipt); after a reply that was never read,
# the write sent again twice makes one note; the used name with other args is refused by the Gate; two sends at the same
# moment make one note; an unnamed write sent twice still makes two; notes_list as the seat counts them. Then the booked
# check of the batch read, as written: tools/review/test_m2_builder.py
# Builder.test_mcp_retry_names_the_same_write_after_reconnect, in a vault of its own. One line: "write_retry_once: green
# (...)" or "write_retry_once: red (<the first answer that was not the expected one>)"; lines "passed: ..." come before
# it. --keep leaves A's folders. Exit 0 green, 1 red, 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
# shellcheck source=../m1/lib.sh
. "$HERE/../m1/lib.sh"
# shellcheck source=seat.sh
. "$HERE/seat.sh"
# shellcheck source=attach.sh
. "$HERE/attach.sh"
while [ $# -gt 0 ]; do
  case "$1" in
    --keep) M1_KEEP=1; shift ;;
    *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;;
  esac
done
# No input of its own: the MCP server it starts reads its standard input from the client, not the caller's.
exec < /dev/null
m1_config
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
T=$(mktemp -d /tmp/m2-write-retry-once.XXXXXX)
trap m1_cleanup EXIT

NAME=${M2_SEAT_NAME:-seat}
RB_ROLE='{"holder":{"kind":"Person","id":"@PERSON@"},"role":"member","reach":"Vault"}'
SEAT=""

# build: M1_PROGRAM, the program of this tree, when none is named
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

# seat_made: the Owner's acts at A's door: the agent invited and let in, its role member, its machine named, its key made
# and enrolled. No key is copied anywhere: this check runs on A alone.
seat_made() {
  ask "people.invite of an agent on A" "$T/inv" oa call people.invite "$(fill "$M2_INVITE" NAME "$NAME")" || return 1
  local inv; inv=$(unwrap < "$T/inv" > "$T/inv.json" && jget "$T/inv.json" invitation) || { WHY="people.invite on A answered no invitation: $(first "$T/inv")"; return 1; }
  SEAT=$(jget "$T/inv.json" person) || { WHY="people.invite on A answered no person: $(first "$T/inv")"; return 1; }
  ask "people.accept of the agent's invitation on A" "$T/acc" oa call people.accept "$(fill "$M2_ACCEPT" INVITATION "$inv")" || return 1
  [ "$(jget "$T/acc" answer)" = done ] || { WHY="people.accept on A did not answer done: $(first "$T/acc")"; return 1; }
  ask "grant.give_role of member to the seat on A" "$T/role" oa call grant.give_role "$(fill "$RB_ROLE" PERSON "$SEAT")" || return 1
  [ "$(jget "$T/role" answer)" = done ] || { WHY="grant.give_role of member to the seat on A did not answer done: $(first "$T/role")"; return 1; }
  ask "machine.name_agent of the seat for machine ${A_MACHINE:0:12} on A" "$T/named" oa call machine.name_agent "$(fill "$M2_NAME_AGENT" PERSON "$SEAT" MACHINE "$A_MACHINE")" || return 1
  [ "$(jget "$T/named" answer)" = done ] || { WHY="machine.name_agent of the seat on A did not answer done: $(first "$T/named")"; return 1; }
  KA=$T/seat
  ask "\`key new <folder> --person <seat>\` on A" "$T/key" oa key new "$KA" --person "$SEAT" || return 1
  local enrol; enrol=$(jget "$T/key" args_raw) || { WHY="\`key new --person\` on A printed no args_raw: $(first "$T/key")"; return 1; }
  local call; call="m2-write-retry-once-enrol-$(basename "$T")"
  oa call people.enrol_key --call "$call" --args-raw "$enrol" > "$T/a.enrol" 2> "$T/a.enrol.err" \
    || { WHY="people.enrol_key of the seat's key on A was refused: $(first "$T/a.enrol.err" "$T/a.enrol")"; return 1; }
  case "$(jget "$T/a.enrol" answer)" in
    done) ;;
    held) owners_confirm "$call" "$enrol" || return 1 ;;
    *) WHY="people.enrol_key of the seat's key on A answered neither done nor held: $(first "$T/a.enrol")"; return 1 ;;
  esac
  passed "the seat ${SEAT:0:12} on A: let in, the role member, its machine named, its key enrolled"
}

said() { python3 -I -c 'import json, sys; d = json.load(open(sys.argv[1])); print(d.get(sys.argv[2], ""))' "$1" "$2" 2>/dev/null; }

write_retry_once() {
  build || return 1
  need_a && need_pack notes || return 1
  seat_made || return 1
  # the kit's lines for this seat, as tools/m2/attach.sh prints them for a company (kit): its MCP config for a harness on A
  PA=$M1_PROGRAM; SEAT_A=$T/a.seat; DOOR_A=$T/a.keys/door; COMPANY=$PLACE; LEAD=$SEAT; KB=$KA; ROOM=""; HARNESS=claude-code
  kit "$NAME" > "$T/kit" 2> "$T/kit.err" || { WHY="the kit of tools/m2/attach.sh printed nothing: $(first "$T/kit.err")"; return 1; }
  local config; config=$(grep -A1 -F -- 'MCP config (Claude Code' "$T/kit" | sed -n 2p)
  [ -n "$config" ] || { WHY="the kit printed no MCP config: $(first "$T/kit")"; return 1; }
  ! grep -q -F -- "$DOOR_A" "$T/kit" || { WHY="the kit's lines name the Owner's side of the door"; return 1; }
  local out=$T/mcp.seat why
  python3 -I "$HERE/write_retry_once_client.py" --config "$config" --place "$PLACE" --person "$SEAT" --mark "$(basename "$T")" > "$out" 2> "$out.err"
  if [ "$(said "$out" ok)" != True ]; then
    why=$(said "$out" why)
    WHY="over MCP on A as the seat: ${why:-the client printed no answer: $(first "$out")}${why:+$( [ -s "$out.err" ] && echo " (the server said: $(first "$out.err"))")}"; return 1
  fi
  passed "over MCP on A as the seat: $(said "$out" line)"
  # the booked check of the batch read (M2-12), as written: it reads the program at $CARGO_TARGET_DIR/debug/oneiron
  mkdir -p "$T/booked/debug" && ln -sf "$M1_PROGRAM" "$T/booked/debug/oneiron"
  ( cd "$ROOT" && CARGO_TARGET_DIR=$T/booked timeout 300 python3 -IB tools/review/test_m2_builder.py Builder.test_mcp_retry_names_the_same_write_after_reconnect ) > "$T/booked.log" 2>&1 \
    || { WHY="the booked check Builder.test_mcp_retry_names_the_same_write_after_reconnect: $(grep -m1 -E 'Error|error|FAIL' "$T/booked.log" | cut -c1-240)"; return 1; }
  passed "the booked check Builder.test_mcp_retry_names_the_same_write_after_reconnect: $(tail -1 "$T/booked.log")"
}

WHY=""
if write_retry_once; then
  echo "write_retry_once: green (as a seat through its keyed door with the MCP server as the kit prints it, each send in a session of its own: a write named by the caller and sent again, after a reply that was read or one that was lost or at the same moment, makes one note and answers with the first answer; the used name with other args is refused; an unnamed write is its own each time; the booked check of M2-12 passes as written)"; exit 0
else echo "write_retry_once: red (${WHY:-no answer})"; exit 1; fi
