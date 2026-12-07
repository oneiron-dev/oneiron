#!/usr/bin/env bash
# start_opens_turn.sh: A VALID SessionStart WITHOUT PROMPT TEXT OPENS ITS TURN (row t07-start-opens-turn; TEAM-07 of the
# batch read of the TEAM: `hook start` read no room when its input held no words, so a harness's SessionStart, which
# names its session and no prompt, opened no turn, and a session that died before its end left the Owner no start).
#   [M1_PROGRAM=<oneiron>] bash tools/m2/start_opens_turn.sh
# With no M1_PROGRAM, the program of this tree is built once (as tools/m2/write_retry_once.sh builds it). Each part is a
# scratch host of its own on this machine (tools/review/test_m2_builder.py's harness); it touches no trial vault and no
# standing vault.
# 1. The booked check of the batch read, copied unchanged: tools/review/test_team_kit_day.py
#    Team.test_a_session_start_without_prompt_opens_a_turn (a SessionStart JSON with a session and no prompt, given a
#    place and a room: exit 0, nothing on the standard error, the room holds one turn and it is Incomplete).
# 2. tools/m2/start_opens_turn_client.py: that open turn begins as a start opens it and names its session; the Stop of
#    the same session keeps the turn as that same turn, Complete, with what was said, and the room holds one turn.
# One line: "start_opens_turn: green (...)" or "start_opens_turn: red (<the first answer not expected>)"; lines
# "passed: ..." come before it. Exit 0 green, 1 red, 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
[ $# = 0 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
exec < /dev/null
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
T=$(mktemp -d /tmp/m2-start-opens-turn.XXXXXX)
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

# run <name> <python file> <test>: one unittest against the program, read at $CARGO_TARGET_DIR/debug/oneiron
run() {
  ( cd "$ROOT" && CARGO_TARGET_DIR=$T/program timeout 300 python3 -IB "$2" "$3" ) > "$T/$1.log" 2>&1 \
    || { WHY="$3 ($2): $(grep -m1 -E 'AssertionError|Error|FAIL' "$T/$1.log" | cut -c1-300)"; return 1; }
  echo "passed: $3 ($2): $(tail -1 "$T/$1.log")"
}

check() {
  build || return 1
  mkdir -p "$T/program/debug" && ln -sf "$M1_PROGRAM" "$T/program/debug/oneiron"
  run booked tools/review/test_team_kit_day.py Team.test_a_session_start_without_prompt_opens_a_turn || return 1
  run session tools/m2/start_opens_turn_client.py StartOpensTurn.test_the_end_of_the_session_completes_the_turn_its_start_opened || return 1
  WHY="the booked check of TEAM-07 passes as written: a SessionStart with a session and no prompt opens one Incomplete turn in the room, nothing on the standard error; that turn names its session, and the Stop of the same session completes that same turn with what was said"
}

if check; then echo "start_opens_turn: green ($WHY)"; exit 0
else echo "start_opens_turn: red (${WHY:-no answer})"; exit 1; fi
