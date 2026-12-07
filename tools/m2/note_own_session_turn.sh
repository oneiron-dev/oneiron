#!/usr/bin/env bash
# note_own_session_turn.sh: A NOTE IS BOOKED TO THE TURN OF THE SESSION THAT WROTE IT, never to an earlier turn of another
# session (row t06-note-own-session-turn; TEAM-06 of the batch read of the TEAM: two sessions of one key kept their own
# answers, but the end of the session that started first credited the other session's note on its `wrote:` line).
#   [M1_PROGRAM=<oneiron>] bash tools/m2/note_own_session_turn.sh [--keep]
# With no M1_PROGRAM, the program of this tree is built once (as tools/m2/idle.sh builds it). Each part runs in its OWN
# vault on this machine (tools/m1/lib.sh), its host started with the seats' side of the door (tools/m2/seat.sh, as
# tools/m2/turn_sessions.sh makes the person and its room); it touches no trial vault and no standing vault.
# 1. The booked check of the batch read, copied unchanged: tools/m2/team_hook_writes.sh (alpha starts and writes its
#    note, beta starts and writes its own, beta ends, alpha ends: each turn is Complete with its own answer, and its
#    `wrote:` line credits its own note alone). It must print "alpha: ... wrote line credits ['alpha']" and the same of
#    beta, and exit 0.
# 2. The other order of the ends: alpha starts and writes, beta starts and writes, ALPHA ends first, then beta; again
#    each turn's `wrote:` line credits its own session's note alone.
# One line: "note_own_session_turn: green (...)" or "note_own_session_turn: red (<the first answer not expected>)".
# --keep leaves the hosts' folders. Exit 0 green, 1 red, 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
KEEP=""
while [ $# -gt 0 ]; do
  case "$1" in
    --keep) KEEP=--keep; shift ;;
    *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;;
  esac
done
exec < /dev/null
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
W=$(mktemp -d /tmp/m2-note-own-session.XXXXXX)
trap 'rm -rf "$W"' EXIT

build() {
  [ -z "$M1_PROGRAM" ] || return 0
  local pkg="" bin=""
  read -r pkg bin < <(python3 -I -c 'import sys, tomllib; t = tomllib.load(open(sys.argv[1], "rb")); p = t["package"]["name"]; b = [x.get("name", p) for x in t.get("bin", [])]; print(p, b[0] if b else p)' "$ROOT/hosts/home/Cargo.toml" 2>/dev/null)
  [ -n "$pkg" ] || { WHY="no M1_PROGRAM, and this tree has no program of hosts/home to build"; return 1; }
  ( cd "$ROOT" && PATH=$HOME/.cargo/bin:$PATH && cargo build -q -p host-node && cargo build -q -p "$pkg" ) > "$W/build.log" 2>&1 \
    || { WHY="the program of this tree does not build: $(grep -m1 -E '^error' "$W/build.log" | cut -c1-200)"; return 1; }
  M1_PROGRAM=$ROOT/target/debug/$bin
  [ -x "$M1_PROGRAM" ] || { WHY="the build left no program target/debug/$bin"; return 1; }
}

booked() {
  M1_PROGRAM=$M1_PROGRAM bash "$HERE/team_hook_writes.sh" $KEEP > "$W/booked" 2>&1
  local status=$?
  local credits; credits=$(grep -E '^(alpha|beta): ' "$W/booked" | tr '\n' ';')
  [ "$status" = 0 ] && grep -qx "alpha: Complete, correct answer; wrote line credits \['alpha'\]" "$W/booked" \
    && grep -qx "beta: Complete, correct answer; wrote line credits \['beta'\]" "$W/booked" \
    || { WHY="the booked check tools/m2/team_hook_writes.sh (exit $status): $(tail -c 600 "$W/booked" | tr '\n' ' ')"; return 1; }
  WHY="the booked check: $credits"
}

# part 2: tools/m2/note_own_session_order.sh, the ends in the other order, in a vault of its own
other_order() {
  M1_PROGRAM=$M1_PROGRAM bash "$HERE/note_own_session_order.sh" $KEEP > "$W/other" 2>&1 \
    || { WHY="${WHY:+$WHY; }the ends in the other order: $(tail -c 600 "$W/other" | tr '\n' ' ')"; return 1; }
  WHY="$WHY; $(tail -1 "$W/other")"
}

note_own_session_turn() {
  build || return 1
  booked || return 1
  other_order || return 1
}

WHY=""
if note_own_session_turn; then echo "note_own_session_turn: green ($WHY)"; exit 0; else echo "note_own_session_turn: red (${WHY:-no answer})"; exit 1; fi
