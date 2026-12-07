#!/usr/bin/env bash
# hole_mcp_no_args_empty_object.sh: A VERB WITHOUT ARGUMENTS TAKES AN EMPTY OBJECT OVER MCP (row
# hole-mcp-no-args-empty-object; ja-ocr's hole of 7 Dec 16:10: pack_list_catalogue refused {} with "invalid type: map,
# expected unit struct Nothing" and took only {"args": null}). Host A is the machine it runs on; it needs no second host.
#   [M1_PROGRAM=<oneiron>] bash tools/m2/hole_mcp_no_args_empty_object.sh [--keep]
# With no M1_PROGRAM, the program of this tree is built. Its own vault on A by tools/m1/lib.sh, the packs notes and talk
# installed; then through the Owner's MCP server (`oneiron mcp`, tools/m2/hole_mcp_no_args_empty_object_client.py, which
# joins a reply's parts by reply_more): every listed tool whose args schema is a form that takes nothing (null, or an
# object without fields) is found from tools/list itself (pack_list_catalogue and grant_show among them, two at least);
# its inputSchema requires nothing; each that reads is called with no arguments member, with {}, with {"args": {}} and
# with {"args": null}, and each answers done with the same output. A write that takes nothing (a room made, the vault
# deleted) has an effect, so it is checked by its schema alone.
# One line: "hole_mcp_no_args_empty_object: green (...)" or "hole_mcp_no_args_empty_object: red (<the first answer not
# expected>)"; lines "passed: ..." come before it. --keep leaves the host's folder. Exit 0 green, 1 red, 2 usage.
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
T=$(mktemp -d /tmp/m2-no-args.XXXXXX)
trap m1_cleanup EXIT

build() {
  [ -z "$M1_PROGRAM" ] || return 0
  ( cd "$ROOT" && PATH=$HOME/.cargo/bin:$PATH && cargo build -q -p host-home ) > "$T/build.log" 2>&1 \
    || { WHY="the program of this tree does not build: $(grep -m1 -E '^error' "$T/build.log" | cut -c1-200)"; return 1; }
  M1_PROGRAM=$ROOT/target/debug/oneiron
  [ -x "$M1_PROGRAM" ] || { WHY="the build left no program target/debug/oneiron"; return 1; }
}

no_args() {
  build || return 1
  need_a && need_pack notes && need_pack talk || return 1
  python3 -I "$HERE/hole_mcp_no_args_empty_object_client.py" \
    -- env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$T/a.keys/door" "$M1_PROGRAM" mcp --place "$PLACE" > "$T/m.out" 2> "$T/m.err"
  local ok why
  ok=$(jget "$T/m.out" ok); why=$(jget "$T/m.out" why)
  [ "$ok" = true ] || [ "$ok" = True ] || { WHY="through the MCP server on A: ${why:-the client printed no answer: $(first "$T/m.out" "$T/m.err")}"; return 1; }
  LINE=$(jget "$T/m.out" line)
  passed "through the MCP server on A: $LINE"
}

WHY=""; LINE=""
if no_args; then echo "hole_mcp_no_args_empty_object: green ($LINE)"; exit 0
else echo "hole_mcp_no_args_empty_object: red (${WHY:-no answer})"; exit 1; fi
