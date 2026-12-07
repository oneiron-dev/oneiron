#!/usr/bin/env bash
# mcp_shapes.sh: THE MCP SURFACE TYPES ITS TWO CURSOR FIELDS AND NAMES A WRONG SHAPE AS A WRONG SHAPE (row hole-mcp-shapes;
# M2-28 and M2-37 of the batch read of M2). Host A is the machine it runs on; it needs no second host.
#   [M1_PROGRAM=<oneiron>] bash tools/m2/mcp_shapes.sh [--keep]
# With no M1_PROGRAM, the program of this tree is built. Its own vault on A by tools/m1/lib.sh, the packs notes and talk
# installed, a room made; then through the Owner's MCP server (`oneiron mcp`, tools/m2/mcp_shapes_client.py): the field
# `after` of talk_read_room and `at` of memory_read_document_at list their real kinds (a text, an object of the fields a
# caller copies; no boolean); the values they name are taken and a boolean is refused naming the field; JSON that is no
# request is -32600, no JSON -32700, tools/call params of the wrong shape -32602 naming the field.
# One line: "mcp_shapes: green (...)" or "mcp_shapes: red (<the first answer not expected>)"; lines "passed: ..." come
# before it. --keep leaves the host's folder. Exit 0 green, 1 red, 2 usage.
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
T=$(mktemp -d /tmp/m2-mcp-shapes.XXXXXX)
trap m1_cleanup EXIT

build() {
  [ -z "$M1_PROGRAM" ] || return 0
  ( cd "$ROOT" && PATH=$HOME/.cargo/bin:$PATH && cargo build -q -p host-home ) > "$T/build.log" 2>&1 \
    || { WHY="the program of this tree does not build: $(grep -m1 -E '^error' "$T/build.log" | cut -c1-200)"; return 1; }
  M1_PROGRAM=$ROOT/target/debug/oneiron
  [ -x "$M1_PROGRAM" ] || { WHY="the build left no program target/debug/oneiron"; return 1; }
}

mcp_shapes() {
  build || return 1
  need_a && need_pack notes && need_pack talk || return 1
  ask "scope.make_room on A" "$T/rm" oa call scope.make_room --place "$PLACE" "$M1_MAKE_ROOM" || return 1
  local room; room=$(room_made "$T/rm") || { WHY="scope.make_room on A did not answer done with a room: $(first "$T/rm")"; return 1; }
  python3 -I "$HERE/mcp_shapes_client.py" --room "$room" --place "$PLACE" --turn "$M1_TURN" --note "$M1_NOTE" \
    -- env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$T/a.keys/door" "$M1_PROGRAM" mcp --place "$PLACE" > "$T/m.out" 2> "$T/m.err"
  local ok why
  ok=$(jget "$T/m.out" ok); why=$(jget "$T/m.out" why)
  [ "$ok" = true ] || [ "$ok" = True ] || { WHY="through the MCP server on A: ${why:-the client printed no answer: $(first "$T/m.out" "$T/m.err")}"; return 1; }
  passed "through the MCP server on A: $(jget "$T/m.out" line)"
}

WHY=""
if mcp_shapes; then echo "mcp_shapes: green (the two cursor fields list their real kinds and are taken as listed; a wrong shape is -32600 or -32602 naming the field)"; exit 0
else echo "mcp_shapes: red (${WHY:-no answer})"; exit 1; fi
