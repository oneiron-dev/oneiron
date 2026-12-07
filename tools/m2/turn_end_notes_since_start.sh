#!/usr/bin/env bash
# turn_end_notes_since_start.sh: THE END HOOK ASKS ONLY FOR THE NOTES WRITTEN SINCE THE TURN'S START (row
# t29-turn-end-notes-since-start; TEAM-29 of the batch read of the TEAM: to name what a turn wrote, `hook end` asked
# notes.list at the place with no kind, no time and no count and dropped the older rows in its own process, so a turn
# that wrote nothing at a place of 32 notes pulled all 32 through the door to find none).
#   [M1_PROGRAM=<oneiron>] bash tools/m2/turn_end_notes_since_start.sh
# With no M1_PROGRAM, the program of this tree is built once (as tools/m2/start_opens_turn.sh builds it). The check is a
# scratch host of its own on this machine (tools/review/test_m2_builder.py's harness, a vault of its OWN); it touches no
# trial vault and no standing vault.
# 1. The booked check of the batch read, copied unchanged: tools/review/test_team_end_bytes.py (32 notes made before a
#    turn opens, none written in it; `hook end` goes through a meter at the door: the turn is kept Complete with no
#    `wrote:` line, and no notes.list reply the end received holds one of the 32).
# One line: "turn_end_notes_since_start: green (...)" or "turn_end_notes_since_start: red (<the first answer not
# expected>)"; lines "passed: ..." come before it. Exit 0 green, 1 red, 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
[ $# = 0 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
exec < /dev/null
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
T=$(mktemp -d /tmp/m2-turn-end-since.XXXXXX)
trap 'rm -rf "$T"' EXIT
WHY=""

build() {
  [ -z "$M1_PROGRAM" ] || return 0
  local pkg="" bin="" target=${CARGO_TARGET_DIR:-$ROOT/target}
  read -r pkg bin < <(python3 -I -c 'import sys, tomllib; t = tomllib.load(open(sys.argv[1], "rb")); p = t["package"]["name"]; b = [x.get("name", p) for x in t.get("bin", [])]; print(p, b[0] if b else p)' "$ROOT/hosts/home/Cargo.toml" 2>/dev/null)
  [ -n "$pkg" ] || { WHY="no M1_PROGRAM, and this tree has no program of hosts/home to build"; return 1; }
  ( cd "$ROOT" && PATH=$HOME/.cargo/bin:$PATH && cargo build -q -p host-node && cargo build -q -p "$pkg" --bin "$bin" ) > "$T/build.log" 2>&1 \
    || { WHY="the program of this tree does not build: $(grep -m1 -E '^error' "$T/build.log" | cut -c1-200)"; return 1; }
  M1_PROGRAM=$target/debug/$bin
  [ -x "$M1_PROGRAM" ] || { WHY="the build left no program $M1_PROGRAM"; return 1; }
}

check() {
  build || return 1
  mkdir -p "$T/program/debug" && ln -sf "$M1_PROGRAM" "$T/program/debug/oneiron"
  ( cd "$ROOT" && CARGO_TARGET_DIR=$T/program timeout 300 python3 -IB tools/review/test_team_end_bytes.py ) > "$T/booked.log" 2>&1 \
    || { WHY="the booked check of TEAM-29 (tools/review/test_team_end_bytes.py): $(grep -m1 -E 'AssertionError|Error|FAIL' "$T/booked.log" | cut -c1-300)"; return 1; }
  local measured
  measured=$(grep -m1 'old notes returned to end' "$T/booked.log" | cut -c1-200)
  echo "passed: the booked check of TEAM-29 (tools/review/test_team_end_bytes.py): $measured"
  WHY="the booked check of TEAM-29 passes as written: a turn that wrote nothing, at a place of 32 notes, is kept Complete with no 'wrote:' line, and the end's notes.list returned none of the 32 ($measured)"
}

if check; then echo "turn_end_notes_since_start: green ($WHY)"; exit 0
else echo "turn_end_notes_since_start: red (${WHY:-no answer})"; exit 1; fi
