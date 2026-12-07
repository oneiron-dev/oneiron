#!/usr/bin/env bash
# table_export_true.sh: THE TABLE'S EXPORT NEVER REPLACES A NEWER TABLE WITH AN OLDER READ AND NEVER PUBLISHES AN EMPTY
# TABLE FOR AN UNREADABLE ROW (row t19-22-export-true; TEAM-19 and TEAM-22 of the batch read of the team).
#   [M1_PROGRAM=<oneiron>] [M1_HOST_B=<ssh name>] bash tools/m2/table_export_true.sh
# First the two booked checks of the batch read, as written: tools/review/test_team_export_order.py (two lane_export of
# tools/m2/lane.sh, the first held after its read until the second has published: table.json stays on the second) and
# tools/review/test_team_export_unreadable.py (a tasks.list page with unreadable 1: the export fails and table.json still
# links the last good export). Then the same order at a real door: its OWN vault on A (tools/m1/lib.sh; with no
# M1_PROGRAM the program of this tree is built), the packs tasks and program, two rows opened at the vault's place; an
# export to a folder of the check's own (on B by ssh when M1_HOST_B is set, else here) is held after the door's read; a
# third row is opened and a second export publishes; then the first ends: both stand under their times, the first with
# 2 rows, table.json links the second with 3; a third export after them is linked. Nothing of an export is deleted.
# One line: "table_export_true: green (...)" or "table_export_true: red: <...>". Exit 0 green, 1 red, 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
[ $# -eq 0 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
# shellcheck source=lane.sh
. "$HERE/lane.sh"
exec < /dev/null
m1_config
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
T=$(mktemp -d /tmp/m2-export-true.XXXXXX)
XB=""
cleanup() { [ -n "$XB" ] && "${M1_SSH[@]}" "$M1_HOST_B" "rm -rf $XB" 2> /dev/null; m1_cleanup; }
trap cleanup EXIT
WHY=""; SAID=""

booked() {
  local t
  for t in test_team_export_order.py test_team_export_unreadable.py; do
    ( cd "$ROOT" && timeout 120 python3 -IB "tools/review/$t" ) > "$T/booked.$t.log" 2>&1 \
      || { WHY="the booked check tools/review/$t failed: $(grep -m1 -E 'Error|FAIL' "$T/booked.$t.log" | cut -c1-240)"; return 1; }
  done
  echo "passed: the booked checks tools/review/test_team_export_order.py and tools/review/test_team_export_unreadable.py, as written"
}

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

# the check's own vault on A, the packs tasks and program; the rows at the vault's place; the destination of its own
vault() {
  build && need_a && need_pack tasks && need_pack program || return 1
  FA=$T; TABLE=$PLACE
  if [ -n "$M1_HOST_B" ]; then
    XB=$("${M1_SSH[@]}" "$M1_HOST_B" 'mktemp -d /tmp/m2-export-true-b.XXXXXX' 2> "$T/xb.err") || { XB=""; WHY="ssh to M1_HOST_B gave no folder: $(first "$T/xb.err")"; return 1; }
    D=$XB; DEST=$M1_HOST_B:$XB; WHERE="a folder on B ($M1_HOST_B) by ssh"
  else
    D=$T/dest; DEST=$D; WHERE="a folder on A (M1_HOST_B is not set)"
  fi
}

open_row() {
  ask "tasks.create of the row $1 at the vault's place on A" "$T/open.$1" oa call tasks.create --place "$TABLE" "$(python3 -I -c '
import json, sys
print(json.dumps({"line": sys.argv[1], "role": "Task", "brief": {"objective": "the piece of " + sys.argv[1], "intent": "unblocks step -", "limits": [], "read_first": [], "done_means": ["true", ""], "ask_when": []},
  "parent": None, "waits_on": [], "due": None, "type_ref": None, "assignee": None, "open_to_take": True, "watch": False, "origin": None, "written_from": []}))' "$1")"
}

# export_n <n> [hold]: lane_export to the destination, in a folder of its own ($T/e<n>), at A's door; held: after the
# door's read it waits for $T/go.<n> (at most 120 s). $T/e<n>.done: the export's place and the newer one table.json links
export_n() {
  local n=$1 hold=${2:-} V=$T
  T=$V/e$n; mkdir -p "$T"
  oa() { ( cd "$V" && ONEIRON_DOOR=$V/a.keys/door timeout "${M1_CALL_SECS:-60}" "$M1_PROGRAM" "$@" ); }
  if [ -n "$hold" ]; then
    eval "door_$(declare -f lane_read_table)"
    lane_read_table() {
      door_lane_read_table "$@" || return 1
      touch "$V/held.$n"; local i
      for ((i = 0; i < 1200; i++)); do [ -e "$V/go.$n" ] && return 0; sleep 0.1; done
      WHY="export $n was held 120 s after its read and never let go"; return 1
    }
  fi
  if lane_export "$DEST"; then printf '%s\n%s\n' "$(basename "$EXPORTED")" "$EXPORT_KEPT" > "$V/e$n.done"; return 0; fi
  printf '%s\n' "$WHY" > "$V/e$n.why"; return 1
}
done_of() { [ -s "$T/e$1.done" ] || { WHY="export $1 failed: $(first "$T/e$1.why")"; return 1; }; F=$(sed -n 1p "$T/e$1.done"); KEPT=$(sed -n 2p "$T/e$1.done"); }
ids_of() { python3 -I -c 'import json, sys; print(",".join(r["id"] for r in json.load(sys.stdin)))'; }

real_door() {
  local p1 i f1 k1 f2 k2 f3 k3 files ids
  vault && open_row r1 && open_row r2 || return 1
  ( export_n 1 hold ) & p1=$!
  for ((i = 0; i < 1200; i++)); do [ -e "$T/held.1" ] && break; kill -0 "$p1" 2> /dev/null || break; sleep 0.1; done
  [ -e "$T/held.1" ] || { wait "$p1"; WHY="export 1 did not reach its hold after the door's read: $(first "$T/e1.why")"; return 1; }
  open_row r3 || { touch "$T/go.1"; wait "$p1"; return 1; }
  ( export_n 2 ); done_of 2 || { touch "$T/go.1"; wait "$p1"; return 1; }
  f2=$F; k2=$KEPT
  touch "$T/go.1"; wait "$p1"
  done_of 1 || return 1; f1=$F; k1=$KEPT
  [ -z "$k2" ] || { WHY="export 2 (read last) left table.json on $k2"; return 1; }
  [ "$(printf '%s\n' "$f1" "$f2" | LC_ALL=C sort | tail -1)" = "$f2" ] && [ "$f1" != "$f2" ] || { WHY="export 1 ($f1) is not named before export 2 ($f2), whose read began after it"; return 1; }
  [ "$k1" = "$f2" ] || { WHY="export 1, read first and ended last, says table.json links '${k1:-itself}', not export 2's $f2"; return 1; }
  files=$(on_b "cd $D && ls table-*.json" 2> /dev/null | tr '\n' ' ')
  [ "$files" = "$f1 $f2 " ] || { WHY="the destination holds '$files', not the two exports $f1 and $f2"; return 1; }
  [ "$(on_b "readlink $D/table.json")" = "$f2" ] || { WHY="table.json links $(on_b "readlink $D/table.json"), not export 2's $f2 (read last)"; return 1; }
  ids=$(on_b "cat $D/table.json" | ids_of) && [ "$ids" = r1,r2,r3 ] || { WHY="table.json gives the rows '$ids', not r1,r2,r3"; return 1; }
  ids=$(on_b "cat $D/$f1" | ids_of) && [ "$ids" = r1,r2 ] || { WHY="export 1 ($f1) gives the rows '$ids', not r1,r2"; return 1; }
  echo "passed: at the real door, export 1 held after its read of r1,r2; r3 opened; export 2 read r1,r2,r3 and published; export 1 ended after it: kept as $f1 (2 rows), table.json links $f2 (3 rows)"
  ( export_n 3 ); done_of 3 || return 1; f3=$F; k3=$KEPT
  [ -z "$k3" ] && [ "$(on_b "readlink $D/table.json")" = "$f3" ] || { WHY="export 3, after both, is not linked by table.json: it links $(on_b "readlink $D/table.json")"; return 1; }
  files=$(on_b "cd $D && ls table-*.json" 2> /dev/null | tr '\n' ' ')
  [ "$files" = "$f1 $f2 $f3 " ] || { WHY="after export 3 the destination holds '$files'"; return 1; }
  SAID="at a real door of its own vault ${A_VAULT:0:12}, to $WHERE: export 1 held after its read (r1,r2) while r3 was opened and export 2 (r1,r2,r3) published; when export 1 ended it stood as $f1 and table.json stayed on $f2; export 3 after them is linked; all three stand"
}

check() {
  booked && real_door || return 1
  SAID="the booked checks test_team_export_order.py and test_team_export_unreadable.py pass as written; $SAID"
}

if check; then echo "table_export_true: green ($SAID)"; exit 0; fi
echo "table_export_true: red: ${WHY:-no answer}"; exit 1
