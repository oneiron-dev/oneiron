#!/usr/bin/env bash
# hole_verbs_listed_when_passed_on.sh: A PACK THAT WAITS ON THE OWNER KEEPS ITS VERBS IN THE TOOL LIST, AND A CALL IS
# REFUSED BY NAME (row hole-verbs-listed-when-passed-on; ja-ocr's hole of 7 Dec 16:10: while talk stood under another
# declaration than the program linked, every talk_ verb vanished from the lead's MCP tool list without a word, so the lead
# could not tell a waiting pack from a missing one). Host A is the machine it runs on; it needs no second host.
#   [M1_PROGRAM=<oneiron>] [M2_RAISED_PROGRAM=<oneiron with talk raised>] bash tools/m2/hole_verbs_listed_when_passed_on.sh [--keep]
# With neither named, this tree's programs are built: cargo build -p host-home --bin oneiron --example oneiron_talk_raised
# (the example: this tree's program with talk's declaration changed and its version one patch up, as in
# tools/m2/hole_upgrade_whole_or_not.sh). Its OWN vault on A by tools/m1/lib.sh:
#   1. this tree's program makes the vault, installs notes and talk, makes a room and posts one turn in it;
#   2. the program with talk raised opens the vault: status names talk as changed, its act pack.accept_upgrade;
#   3. through the Owner's MCP server of that program (`oneiron mcp`, tools/m2/hole_verbs_listed_when_passed_on_client.py,
#      which joins a reply's parts by reply_more): tools/list has talk_read_room and every talk_ tool, each description
#      STARTING with the one sentence that the pack talk is in force under another declaration and waits on the Owner's
#      pack.accept_upgrade; a call of talk_read_room is refused by name, gate.not_available_here;
#   4. the Owner's one `accept-upgrade talk` answers done; status names no pack as changed;
#   5. the same server's tools/list has talk_read_room without that sentence, and the call answers done with the turn.
# One line: "hole_verbs_listed_when_passed_on: green (...)" or "hole_verbs_listed_when_passed_on: red (<the first answer
# not expected>)"; lines "passed: ..." come before it. --keep leaves the host's folder. Exit 0 green, 1 red, 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
# shellcheck source=../m1/lib.sh
. "$HERE/../m1/lib.sh"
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
RAISED=${M2_RAISED_PROGRAM:-}
case "$RAISED" in ""|/*) ;; *) RAISED=$PWD/$RAISED ;; esac
T=$(mktemp -d /tmp/m2-verbs-passed-on.XXXXXX)
trap m1_cleanup EXIT

build() {
  [ -z "$M1_PROGRAM" ] || [ -z "$RAISED" ] || return 0
  local target=${CARGO_TARGET_DIR:-target}
  case "$target" in /*) ;; *) target=$ROOT/$target ;; esac
  ( cd "$ROOT" && PATH=$HOME/.cargo/bin:$PATH && cargo build -q -p host-home --bin oneiron --example oneiron_talk_raised ) > "$T/build.log" 2>&1 \
    || { WHY="the programs of this tree do not build: $(grep -m1 -E '^error' "$T/build.log" | cut -c1-200)"; return 1; }
  [ -n "$M1_PROGRAM" ] || M1_PROGRAM=$target/debug/oneiron
  [ -n "$RAISED" ] || RAISED=$target/debug/examples/oneiron_talk_raised
  [ -x "$M1_PROGRAM" ] && [ -x "$RAISED" ] || { WHY="the build left no program $M1_PROGRAM or $RAISED"; return 1; }
  # each program copied once into this run's folder: a later build in the same target folder changes nothing here
  cp "$M1_PROGRAM" "$T/base" && cp "$RAISED" "$T/raised" || { WHY="the programs were not copied for this run"; return 1; }
  M1_PROGRAM=$T/base; RAISED=$T/raised
}
# changed_names <status file>: the packs status names as changed, by name
changed_names() { python3 -I -c 'import json, sys; print(" ".join(c["pack"] for c in json.load(open(sys.argv[1])).get("packs_changed") or []))' "$1" 2>/dev/null; }
# through_mcp <phase> <out>: the client against the Owner's MCP server of the program running now; LINE: what it read
through_mcp() {
  python3 -I "$HERE/hole_verbs_listed_when_passed_on_client.py" --phase "$1" --room "$ROOM" --turn "$TURN" \
    -- env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$T/a.keys/door" "$M1_PROGRAM" mcp --place "$PLACE" > "$2" 2> "$2.err"
  local ok; ok=$(jget "$2" ok)
  LINE=$(jget "$2" line)
  [ "$ok" = true ] || [ "$ok" = True ] || { WHY="through the MCP server on A ($1): $(jget "$2" why || true)$( [ -s "$2" ] || first "$2.err")"; return 1; }
}

check() {
  build || return 1
  local raised=$RAISED
  # ---- 1. the vault on this tree's program, notes and talk installed, a room and one turn
  need_a && need_pack notes && need_pack talk || return 1
  ask "scope.make_room on A" "$T/rm" oa call scope.make_room --place "$PLACE" "$M1_MAKE_ROOM" || return 1
  ROOM=$(room_made "$T/rm") || { WHY="scope.make_room on A did not answer done with a room: $(first "$T/rm")"; return 1; }
  ask "talk.turn.post on A" "$T/t1" oa call talk.turn.post --place "$PLACE" "$(fill "$M1_TURN" ROOM "$ROOM" THREAD null HEAD null TEXT "the vertical scans of the order are read")" || return 1
  TURN=$(unwrap < "$T/t1" > "$T/t1.json" && jget "$T/t1.json" turn) && [ -n "$TURN" ] || { WHY="talk.turn.post answered no turn: $(first "$T/t1")"; return 1; }
  ask "\`status\` on A on this tree's program" "$T/status.base" oa status || return 1
  [ -z "$(changed_names "$T/status.base")" ] || { WHY="\`status\` on A on this tree's program names a pack as changed: $(first "$T/status.base")"; return 1; }
  passed "this tree's program made the vault, installed notes and talk, made a room and posted a turn in it"
  # ---- 2. the program with talk raised opens the vault: talk stands under the older declaration
  stop_a; M1_PROGRAM=$raised; start_a "${A_FLAGS[@]}" || return 1
  ask "\`status\` on A on the program with talk raised" "$T/status.raised" oa status || return 1
  [ "$(changed_names "$T/status.raised")" = talk ] || { WHY="\`status\` on A on the program with talk raised does not name talk alone as changed: $(first "$T/status.raised")"; return 1; }
  grep -q 'pack.accept_upgrade' "$T/status.raised" || { WHY="\`status\` on A does not name the act pack.accept_upgrade: $(first "$T/status.raised")"; return 1; }
  passed "the program with talk raised opened the vault: status names talk as changed, its act pack.accept_upgrade"
  # ---- 3. the tool list keeps talk's verbs, each saying first that it waits; a call is refused by name
  through_mcp waits "$T/mcp.waits" || return 1
  SAID_WAITS=$LINE
  passed "before the Owner's accept, through the MCP server: $LINE"
  # ---- 4. the Owner's one act
  ask "\`accept-upgrade talk\` at the Owner's side on A" "$T/accept" oa accept-upgrade talk || return 1
  [ "$(jget "$T/accept" answer)" = done ] || { WHY="\`accept-upgrade talk\` on A did not answer done: $(first "$T/accept.err" "$T/accept")"; return 1; }
  sleep "${M1_TURN_SECS:-2}"   # as an install, the act comes into force at the host's next turn
  local i
  for i in $(seq 1 20); do
    oa status > "$T/status.after" 2> "$T/status.after.err" && [ -z "$(changed_names "$T/status.after")" ] && break
    sleep 1
  done
  [ -z "$(changed_names "$T/status.after")" ] || { WHY="\`status\` on A after the Owner's accept still names $(changed_names "$T/status.after") as changed: $(first "$T/status.after")"; return 1; }
  passed "the Owner's \`accept-upgrade talk\` answered done and status names no pack as changed"
  # ---- 5. the same call answers
  through_mcp answers "$T/mcp.answers" || return 1
  SAID_ANSWERS=$LINE
  passed "after the Owner's accept, through the MCP server: $LINE"
}

WHY=""; LINE=""; ROOM=""; TURN=""; SAID_WAITS=""; SAID_ANSWERS=""
if check; then echo "hole_verbs_listed_when_passed_on: green (in its own vault on A, talk standing under the older declaration with the program of talk raised at its door: $SAID_WAITS; after the Owner's accept-upgrade talk: $SAID_ANSWERS)"; exit 0
else echo "hole_verbs_listed_when_passed_on: red (${WHY:-no answer})"; exit 1; fi
